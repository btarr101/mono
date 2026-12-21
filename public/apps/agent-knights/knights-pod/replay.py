"""Replay a finished Knights-Pod game on a simulator build, timing every engine step.

Only one seat ever holds a decision, so submitting that seat's next logged payload rebuilds the
exact action order. No model runs: the time measured is the engine's alone. At the end the replayed
history is compared with the original, so this also checks that an engine change kept every menu
and every outcome the same.

    python knights-pod/replay.py knights-pod/runs/campaign-<ts>/<seed> [--exe ...] [--cards ...] [--steps N]
"""

import argparse
import json
import pathlib
import sys
import time

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from game import create
from mcp import CARDS, SIMULATOR, Simulator


def main():
    a = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    a.add_argument('game', type=pathlib.Path, help='a game folder inside a run (pod.json, *.dck, private-seat-N.jsonl)')
    a.add_argument('--exe', type=pathlib.Path, default=SIMULATOR)
    a.add_argument('--cards', type=pathlib.Path, default=CARDS)
    a.add_argument('--steps', type=int, default=None, help='stop after this many decisions')
    a.add_argument(
        '--lazy',
        action=argparse.BooleanOptionalAction,
        default=None,
        help='whether the game was recorded with lazy_priority_seats (default: pod.json, else off)',
    )
    a.add_argument('--slow', type=float, default=3.0, help='print steps slower than this many seconds')
    args = a.parse_args()
    pod = json.loads((args.game / 'pod.json').read_text('utf8'))
    seating = pod['seating']
    paths = {n: args.game / f'{n}.dck' for n in seating}
    queues = [[json.loads(l) for l in open(args.game / f'private-seat-{i}.jsonl', encoding='utf8')] for i in range(len(seating))]
    lazy = pod.get('lazy_priority', False) if args.lazy is None else args.lazy
    with Simulator(args.exe, args.cards, args.game / 'replay-simulator.log', timeout=3600) as sim:
        t = time.monotonic()
        created, _ = create(sim, seating, paths, pod['seed'], 120, lazy=lazy)
        print(f'create_game {time.monotonic() - t:.1f}s', flush=True)
        gid = created['game_id']
        tokens = created['seat_tokens']

        def pending():
            for s, token in enumerate(tokens):
                pa = sim.call('get_game_state', game_id=gid, token=token)['state'].get('pending_game_action')
                if pa:
                    return s, pa
            return None

        steps = 0
        engine = 0.0
        limit = args.steps or 10**9
        while steps < limit:
            if sim.call('get_game', game_id=gid)['status'] != 'running':
                break
            found = pending()
            if found is None:
                time.sleep(0.02)
                continue
            s, pa = found
            if not queues[s]:
                print(f'seat {s} log exhausted at step {steps}')
                break
            rec = queues[s].pop(0)
            submit = dict(game_id=gid, seat_token=tokens[s], action_id=pa['action_id'], action=rec['payload'])
            if pa.get('significant'):
                submit['thought'] = 'replay'
            t0 = time.monotonic()
            sim.call('submit_game_action', **submit)
            while True:
                meta = sim.call('get_game', game_id=gid)
                if meta['status'] != 'running' or pending():
                    break
                time.sleep(0.02)
            dt = time.monotonic() - t0
            engine += dt
            steps += 1
            if dt > args.slow:
                print(
                    f'slow step {steps}: {dt:.1f}s, round {meta["round"]} turn {meta["turn"]} {meta["phase"]}, '
                    f'after seat {s} {rec["kind"][:40]!r}',
                    flush=True,
                )
        print(f'steps={steps} engine={engine:.1f}s outcome={sim.call("get_game", game_id=gid).get("outcome")}')
        history = []
        offset = 0
        while offset is not None:
            page = sim.call('get_game_history', game_id=gid, token=created['admin_token'], offset=offset, limit=200)
            history += page.get('events', [])
            offset = page.get('next_offset')
    with open(args.game / 'replay-history.jsonl', 'w', encoding='utf8') as f:
        for e in history:
            f.write(json.dumps(e, ensure_ascii=False) + '\n')
    original = args.game / 'history.jsonl'
    if original.exists() and args.steps is None:
        # An event's phase label is the server's phase when the event batch was flushed, which happens when a seat
        # is asked; with --lazy fewer seats are asked, so labels may lag. Everything else comes from the engine.
        def key(h, label=False):
            return [
                json.dumps({k: v for k, v in e['payload'].items() if label or k != 'phase'}, sort_keys=True)
                for e in h
                if e['payload'].get('type') == 'game'
            ]

        old = [json.loads(l) for l in open(original, encoding='utf8')]
        same = key(old) == key(history)
        labels = sum(a != b for a, b in zip(key(old, True), key(history, True)))
        print(
            f'history identical to the original game ({len(key(history))} events; {labels} phase labels differ)'
            if same
            else 'HISTORY DIFFERS from the original game'
        )
        sys.exit(0 if same else 1)


if __name__ == '__main__':
    main()
