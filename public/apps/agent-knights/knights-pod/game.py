"""Play one four-seat Commander game on the Agent Knights simulator with Knights-Pod seat pilots."""

import collections
import contextlib
import json
import os
import queue
import threading
import time
import traceback

from decks import decklist, oracle, read_dck, substitute, unsupported
from mcp import Simulator, ToolError
from seat import SeatPilot


def target_wire(t):
    if t['kind'] == 'player':
        return {'kind': 'player', 'seat': t['seat']}
    return {'kind': t['kind'], 'object_id': t['object_id']}


def fallback(pa):
    """A legal low-impact answer for when a pilot's choice is rejected."""
    ch = pa['choices']
    k = ch['kind']
    if k == 'priority':
        a = next((a for a in ch['actions'] if a['kind'] in ('pass_priority', 'keep_opening_hand')), ch['actions'][0])
        return {'action_index': a['index']}
    if k == 'mana_payment':
        return {'kind': 'mana_payment', 'action': 'auto' if ch.get('payable') else 'cancel'}
    if k == 'boolean':
        return {'kind': 'boolean', 'value': False}
    if k == 'attackers':
        attackers = []
        for o in ch['options']:
            if o['must_attack'] and o['valid_targets']:
                attackers.append({'creature': o['creature']['object_id'], 'target': target_wire(o['valid_targets'][0])})
        return {'kind': 'attackers', 'attackers': attackers}
    if k == 'blockers':
        return {'kind': 'blockers', 'blockers': []}
    if k == 'objects':
        return {'kind': 'objects', 'object_ids': [c['object_id'] for c in ch['candidates'] if c['legal']][: ch['min']]}
    if k == 'options':
        return {'kind': 'options', 'indices': [o['index'] for o in ch['options'] if o['legal']][: ch['min']]}
    if k == 'targets':
        out = []
        for r in ch['requirements']:
            legal = r['legal_targets'] or (r['legal_target_sets'][0] if r['legal_target_sets'] else [])
            out += [target_wire(t) for t in legal[: r['min_targets']]]
        return {'kind': 'targets', 'targets': out}
    if k == 'number':
        return {'kind': 'number', 'value': ch['min']}
    if k == 'text':
        names = ch.get('allowed_names') or []
        return {'kind': 'text', 'text': names[0] if names else ch.get('initial_value') or ''}
    if k == 'order':
        return {'kind': 'objects', 'object_ids': [i['object_id'] for i in ch['items']]}
    if k == 'colors':
        avail = list(dict.fromkeys(ch['available_colors']))
        count = ch['count']
        if not avail or not count:
            colors = []
        elif ch.get('same_color'):
            colors = [avail[0]] * count
        else:
            colors = [avail[i % len(avail)] for i in range(count)]
        return {'kind': 'colors', 'colors': colors}
    if k == 'counters':
        left = ch['min_total']
        alloc = []
        for c in ch['available']:
            n = min(left, c['available'])
            if n:
                alloc.append({'index': c['index'], 'count': n})
                left -= n
        return {'kind': 'counters', 'counters': alloc}
    if k == 'distribution':
        targets = ch['targets']
        remaining = ch['total']
        dist = []
        for i, target in enumerate(targets):
            reserved = ch['min_per_target'] * (len(targets) - i - 1)
            amount = min(max(remaining - reserved, 0), remaining)
            if amount:
                dist.append({'target': target_wire(target['target']), 'amount': amount})
            remaining -= amount
        return {'kind': 'distribution', 'distribution': dist}
    if k == 'partition':
        return {'kind': 'partition', 'object_ids': []}
    if k == 'proliferate':
        return {'kind': 'proliferate', 'permanents': [], 'players': []}
    return None


def thought(rec):
    plan = f" Plan: {rec['plan']}." if rec.get('plan') else ''
    what = rec.get('selection') or rec.get('why', '')
    text = f"{rec['kind'][:70]}: {what[:80]} ({rec['route']}).{plan}"
    return ' '.join(text.split()[:40])


def all_thoughts(sim, seat_token):
    thoughts = []
    after = None
    while True:
        page = sim.call('get_thoughts', seat_token=seat_token, after=after, limit=200)
        thoughts += page.get('thoughts', [])
        after = page.get('next')
        if after is None:
            return thoughts


# Seat.priority passes in every window except its own main phase with an empty stack and a response to another
# player's stack object. Telling Agent Knights so lets the engine pass for the seat elsewhere without building the
# menu, which is most of the engine's time; the game is unchanged. KNIGHTS_LAZY_PRIORITY=0 turns it off.
LAZY_PRIORITY = os.environ.get('KNIGHTS_LAZY_PRIORITY', '1') != '0'


def created(sim, reply):
    """Wait for create_game to finish. Newer simulators build the game in the background and report a rejected deck
    through get_create_status, so a failure is raised as the ToolError older simulators raised from create_game."""
    while reply.get('state') not in (None, 'ready'):
        if reply['state'] == 'failed':
            raise ToolError(reply.get('message') or 'create_game failed')
        time.sleep(0.2)
        reply = sim.call('get_create_status', game_id=reply['game_id'])
    return reply


def create(sim, seating, paths, seed, max_turns, replace=None, lazy=None):
    """replace(name) -> new .dck path, used when Agent Knights rejects a deck for reasons other than card support."""
    lazy = LAZY_PRIORITY if lazy is None else lazy
    extra = {'lazy_priority_seats': list(range(len(seating)))} if lazy else {}
    decks = [list(read_dck(paths[n])) for n in seating]
    swaps = {}
    for _ in range(12):
        try:
            return created(
                sim,
                sim.call(
                    'create_game',
                    decks=[decklist(c, m) for _, c, m in decks],
                    deck_names=[d[0] for d in decks],
                    player_names=list(seating),
                    base_seed=seed,
                    max_turns=max_turns,
                    table_talk='off',
                    silent_seats=list(range(len(seating))),
                    action_timeout_ms=0,
                    **extra,
                ),
            ), swaps
        except ToolError as e:
            names = {n for _, c, m in decks for n in (*c, *m)}
            bad = unsupported(str(e), names)
            if not bad:
                # E.g. Agent Knights reads a double-faced commander's identity from its front face only.
                named = [sum(f'{n} is outside' in str(e) for n in m) for _, c, m in decks]
                i = max(range(len(decks)), key=named.__getitem__)
                if not named[i] or replace is None or seating[i] == 'Zur':
                    raise
                decks[i] = list(read_dck(replace(seating[i])))
                swaps.setdefault(seating[i], {})['deck rejected'] = str(e)[:200]
                continue
            for i, (_, c, m) in enumerate(decks):
                hit = [b for b in bad if b in c or b in m]
                if hit:
                    decks[i][2], swapped, basic = substitute(c, m, hit)
                    swaps.setdefault(seating[i], {}).update({k: f'{v} -> {basic}' for k, v in swapped.items()})
    raise RuntimeError('Could not build legal decks after substitutions')


def watch(sim, gid, token, seat, events, stop):
    """Long-poll one seat's update stream and queue every batch that brings a pending action, or the end of the game."""
    cursor = None
    try:
        while not stop.is_set():
            batch = sim.call('get_game_updates', game_id=gid, seat_token=token, cursor=cursor, timeout_ms=1000)
            cursor = batch['cursor']
            if batch['metadata']['status'] != 'running':
                events.put(('end', seat, batch))
                return
            if any(e['kind'] == 'game_action_pending' for e in batch['events']):
                events.put(('pending', seat, batch))
    except Exception as e:
        if not stop.is_set():
            events.put(('error', seat, e))


def play(folder, seed, seating, paths, cfg, servers=None, replace=None, sim=None):
    """seating: player names in seat order; paths: name -> .dck; servers: one llm.Llama per seat or None."""
    start = time.monotonic()
    cards = oracle(str(cfg.cards))
    result = dict(seed=seed, seating=list(seating), status='interrupted')
    # A shared simulator keeps Ironsmith's compiled cards warm; a cold create_game compiles ~400 cards (about a minute).
    with contextlib.nullcontext(sim) if sim else Simulator(cfg.exe, cfg.cards, folder / 'simulator.log') as sim:
        created, swaps = create(sim, seating, paths, seed, cfg.max_turns, replace)
        # replay.py recreates the game with the same lazy_priority_seats setting.
        pod = json.loads((folder / 'pod.json').read_text('utf8'))
        pod['lazy_priority'] = LAZY_PRIORITY
        (folder / 'pod.json').write_text(json.dumps(pod, indent=2, ensure_ascii=False), 'utf8')
        gid = created['game_id']
        tokens = created['seat_tokens']
        admin = created['admin_token']
        commanders = [s['commanders'] for s in created['metadata']['seats']]
        pilots = [
            SeatPilot(i, n, list(seating), commanders, cards, servers[i] if servers else None, seed)
            for i, n in enumerate(seating)
        ]
        counts = collections.defaultdict(collections.Counter)
        routes = collections.Counter()
        errors = 0
        meta = created['metadata']
        traces = [(folder / f'private-seat-{i}.jsonl').open('w', encoding='utf8') for i in range(len(seating))]
        # Event-driven: one long-poll per seat wakes this loop the moment a decision is pending.
        events = queue.Queue()
        stop = threading.Event()
        for s in range(len(seating)):
            threading.Thread(target=watch, args=(sim, gid, tokens[s], s, events, stop), daemon=True).start()
        try:
            while True:
                left = cfg.clock - (time.monotonic() - start)
                if left <= 0:
                    result['status'] = 'timeout'
                    break
                try:
                    what, s, batch = events.get(timeout=min(left, 5))
                except queue.Empty:
                    continue
                if what == 'error':
                    raise batch
                meta = batch['metadata']
                if what == 'end':
                    result['status'] = 'complete' if meta['status'] == 'finished' else meta['status']
                    break
                st = batch.get('seat_state') or sim.call('get_game_state', game_id=gid, token=tokens[s])['state']
                pa = st.get('pending_game_action')
                if not pa:
                    continue
                t0 = time.monotonic()
                try:
                    payload, rec = pilots[s].decide(st, pa)
                except Exception as e:
                    payload, rec = fallback(pa), dict(kind=pa['choices']['kind'], route='fallback', error=str(e)[:300])
                    errors += 1
                args = dict(game_id=gid, seat_token=tokens[s], action_id=pa['action_id'], action=payload)
                if pa['significant']:
                    args['thought'] = thought(rec)
                try:
                    sim.call('submit_game_action', **args)
                except ToolError as e:
                    rec['payload_rejected'] = args['action']
                    errors += 1
                    rec['rejected'] = str(e)[:300]
                    rec['route'] = 'fallback'
                    args['action'] = fallback(pa)
                    if args['action'] is None:
                        raise
                    try:
                        sim.call('submit_game_action', **args)
                    except ToolError as e2:
                        raise RuntimeError(
                            json.dumps(
                                dict(error=str(e2), first=rec['payload_rejected'], fallback=args['action'], choices=pa['choices'])
                            )[:3000]
                        )
                for note in pilots[s].journal:
                    sim.call('record_thought', seat_token=tokens[s], text=note)
                pilots[s].journal.clear()
                rec['payload'] = args['action']
                rec.update(round=meta['round'], turn=meta['turn'], phase=meta['phase'], ms=round((time.monotonic() - t0) * 1000))
                traces[s].write(json.dumps(rec, ensure_ascii=False) + '\n')
                counts[seating[s]][rec['kind'].split()[0].rstrip(':')] += 1
                routes[rec['route']] += 1
                if errors >= cfg.max_errors:
                    raise RuntimeError(f'{errors} pilot errors')
        except Exception:
            (folder / 'failure.txt').write_text(traceback.format_exc(), 'utf8')
            result['status'] = 'invalid run'
        finally:
            stop.set()
            for f in traces:
                f.close()
        meta = sim.call('get_game', game_id=gid)
        history = []
        offset = 0
        while offset is not None:
            page = sim.call('get_game_history', game_id=gid, token=admin, offset=offset, limit=200)
            history += page.get('events', [])
            offset = page.get('next_offset')
        with (folder / 'history.jsonl').open('w', encoding='utf8') as f:
            for e in history:
                f.write(json.dumps(e, ensure_ascii=False) + '\n')
        journals = {seating[i]: all_thoughts(sim, tokens[i]) for i in range(len(seating))}
        (folder / 'thoughts.json').write_text(json.dumps(journals, indent=1, ensure_ascii=False), 'utf8')
    out = meta.get('outcome') or {}
    result.update(
        winner=seating[out['seat']] if out.get('kind') == 'winner' else None,
        reason=out.get('reason'),
        error=meta.get('error'),
        round=meta['round'],
        turn=meta['turn'],
        commanders=dict(zip(seating, commanders)),
        decisions=counts,
        routes=routes,
        errors=errors,
        substitutions=swaps,
        seconds=round(time.monotonic() - start),
        pilots='heuristic' if not servers else servers[0].model.name,
    )
    (folder / 'result.json').write_text(json.dumps(result, indent=2, ensure_ascii=False), 'utf8')
    return result
