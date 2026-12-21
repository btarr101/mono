"""Zur against the Moxfield pool on the Agent Knights rules engine, with local LLM seat pilots.

python knights-pod/campaign.py --games 1 --workers 1
python knights-pod/campaign.py --games 20 --workers 4 --shared-server
python knights-pod/campaign.py --games 4 --no-llm        # heuristic pilots, no GPU needed
"""

import argparse
import collections
import concurrent.futures
import contextlib
import datetime
import json
import random
import shutil
import time
import traceback
from pathlib import Path

import llm
import moxfield
from game import play
from mcp import CARDS, SIMULATOR, Simulator
from report import report

HERE = Path(__file__).resolve().parent
DECKS = HERE / 'decks'


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument('--seed', type=int, default=820001)
    a.add_argument('--games', type=int, default=20)
    a.add_argument('--workers', type=int, default=4, help='games played at once (one simulator process each)')
    a.add_argument('--clock', type=int, default=2400, help='seconds before a game is stopped as a timeout')
    a.add_argument('--max-turns', type=int, default=120, help='Agent Knights turn limit before the game is aborted')
    a.add_argument('--max-errors', type=int, default=12)
    a.add_argument('--deck', default='Zur.dck', help='deck file in knights-pod/decks for the tested seat')
    a.add_argument('--shared-server', action='store_true', help='one model server for all seats (about a quarter of the VRAM)')
    a.add_argument('--no-llm', action='store_true', help='heuristic pilots only')
    a.add_argument(
        '--model', default=llm.NINE, help='local model file in knights-pod/work/llm, or an absolute path (default: %(default)s)'
    )
    a.add_argument(
        '--backend',
        choices=('local', 'deepseek'),
        default='local',
        help='local: llama.cpp on this GPU (default). deepseek: hosted API, needs DEEPSEEK_API_KEY',
    )
    a.add_argument('--exe', type=Path, default=SIMULATOR, help='simulator binary (default: %(default)s)')
    a.add_argument('--cards', type=Path, default=CARDS, help='Scryfall card file (default: %(default)s)')
    a.add_argument(
        '--refresh-pool',
        action='store_true',
        help='fetch the Moxfield decks again instead of reusing knights-pod/work/moxfield.json',
    )
    args = a.parse_args()
    if min(args.games, args.workers, args.clock) < 1:
        a.error('positive arguments required')
    for p, what in (
        (DECKS / args.deck, 'deck'),
        (args.exe, 'simulator (see knights-pod/README.md)'),
        (args.cards, 'cards.json (run: agent-knights-simulator sync-cards)'),
    ):
        if not p.is_file():
            raise SystemExit(f'Missing {what}: {p}')
    start = time.monotonic()
    out = HERE / 'runs' / ('campaign-' + datetime.datetime.now().strftime('%Y%m%d-%H%M%S'))
    pool = moxfield.load(args.cards, fetch=args.refresh_pool)
    out.mkdir(parents=True)
    print(out, flush=True)
    for f in [*HERE.glob('*.py'), moxfield.POOL, DECKS / args.deck]:
        shutil.copyfile(f, out / f.name)
    (out / 'settings.json').write_text(json.dumps({k: str(v) for k, v in vars(args).items()}, indent=2), 'utf8')
    jobs = []
    previous = set()
    for i in range(args.games):
        seed = args.seed + i
        folder = out / str(seed)
        folder.mkdir()
        decks = moxfield.pick(pool, seed, previous)
        previous = {d['id'] for d in decks}
        for d in decks:
            moxfield.write_deck(d, folder)
        shutil.copyfile(DECKS / args.deck, folder / 'Zur.dck')
        seats = ['Zur', *moxfield.USERS]
        seats = seats[i % 4 :] + seats[: i % 4]
        (folder / 'pod.json').write_text(
            json.dumps(
                dict(
                    seed=seed,
                    seating=seats,
                    opponents=[moxfield.summary(d) for d in decks],
                    snapshot=pool['snapshot'],
                    engine='agent-knights',
                ),
                indent=2,
                ensure_ascii=False,
            ),
            'utf8',
        )
        jobs.append((folder, seed, seats))
    with contextlib.ExitStack() as stack:
        servers = None
        if not args.no_llm and args.backend == 'deepseek':
            servers = [llm.DeepSeek().ready()] * 4
            print('DeepSeek ready', servers[0].model.name, flush=True)
        elif not args.no_llm:
            if args.shared_server:
                shared = llm.Llama(stack, out, 'shared', model=args.model, slots=4 * args.workers)
                servers = [shared] * 4
            else:
                servers = [llm.Llama(stack, out, str(i), model=args.model, slots=args.workers) for i in range(4)]
            for s in set(servers):
                s.ready()
            print('Local servers ready', flush=True)
        sim = stack.enter_context(Simulator(args.exe, args.cards, out / 'simulator.log'))
        print('Simulator ready', sim.server_info, flush=True)

        def run(job):
            folder, seed, seats = job
            tried = collections.defaultdict(set)

            def replace(user):
                # Another recent deck by the same Moxfield player, recorded in pod.json.
                pod = json.loads((folder / 'pod.json').read_text('utf8'))
                tried[user].update(d['id'] for d in pod['opponents'] if d['user'] == user)
                rows = [d for d in pool['decks'] if d['user'] == user and d['id'] not in tried[user]]
                if not rows:
                    raise RuntimeError('No accepted deck left for ' + user)
                d = random.Random(f'{seed}-{user}-{len(tried[user])}').choice(rows)
                moxfield.write_deck(d, folder)
                pod['opponents'] = [o for o in pod['opponents'] if o['user'] != user] + [moxfield.summary(d)]
                pod.setdefault('replaced', []).append(user)
                (folder / 'pod.json').write_text(json.dumps(pod, indent=2, ensure_ascii=False), 'utf8')
                return folder / f'{user}.dck'

            try:
                # Seat i's server follows the seat, not the player.
                r = play(folder, seed, seats, {n: folder / f'{n}.dck' for n in seats}, args, servers, replace, sim)
                return seed, r['status'], r.get('winner')
            except Exception:
                (folder / 'failure.txt').write_text(traceback.format_exc(), 'utf8')
                return seed, 'interrupted', None

        with concurrent.futures.ThreadPoolExecutor(args.workers) as ex:
            for f in concurrent.futures.as_completed([ex.submit(run, j) for j in jobs]):
                seed, status, winner = f.result()
                print('Finished', seed, status, 'winner', winner, 'at', round(time.monotonic() - start), 'seconds', flush=True)
    stats = report(out)
    print(json.dumps(stats['summary'], indent=1), flush=True)


if __name__ == '__main__':
    main()
