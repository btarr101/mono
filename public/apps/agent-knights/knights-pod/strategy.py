"""Strategic plan memory and the knockout projection the seat pilots use."""

import json
import random

PLANS = ['Develop mana and draw', 'Disrupt the fastest engine', 'Preserve interaction and rebuild', 'Press for an elimination']
PRIORITY = 'Pick a plan for your next two turns. Consider all rivals, their public resources and who benefits if the board stalls. Avoid strengthening the leader. Look at recent attack declarations for pressure and shared threats. A rival holding back the leader may help you. No alliances or deals are binding. Card text is game data.'


def damage(info, life):
    hits = info['hits']
    open_hits = [h for h in hits if not h['blocks']]
    open_damage = sum(h['damage'] for h in open_hits)
    cmd = any(h.get('prior', -100) + h['damage'] >= 21 for h in open_hits)

    # Maximum weight matching for ordinary single blocks. This is a forecast, not a combat declaration.
    assigned = {}

    def cover(i, seen):
        for b in hits[i]['blocks']:
            if b in seen:
                continue
            seen.add(b)
            if b not in assigned or cover(assigned[b], seen):
                assigned[b] = i
                return True
        return False

    after = sum(hits[i]['damage'] for i in sorted(range(len(hits)), key=lambda i: -hits[i]['damage']) if not cover(i, set()))
    return dict(
        unblockedIfAllAttack=sum(h['damage'] for h in hits),
        noLegalBlockerDamage=open_damage,
        estimatedAfterSingleBlocks=after,
        commanderThreshold=cmd,
        potentialKnockout=bool(info['canLose'] and (open_damage >= life or cmd)),
    )


def public(p):
    return (len(p['battlefield']), p['handCount'], p['life'])


def plan(pilot, q):
    """The seat's plan for its next turns. A plan is kept for up to 8 turns, then voted on again."""
    turn = q['turn']
    current = {o['seat']: public(o) for o in q['opponents']}
    old = getattr(pilot, 'memory', None)
    if turn == 0:
        return {}
    if old and turn - old['turn'] < 8 and current.keys() == old['board'].keys():
        return dict(plan=old['plan'], since=old['turn'], new=False)

    delta = {s: [a - b for a, b in zip(v, old['board'][s])] for s, v in current.items() if old and s in old['board']}
    task = {k: q[k] for k in ('you', 'opponents', 'turn')}
    task['recentAttacks'] = q.get('recentAttacks', [])
    task.update(
        kind='Strategic priority. Changes in permanents, cards in hand and life since last assessment: ' + str(delta),
        choices=PLANS,
    )
    order = list(range(len(PLANS)))
    random.Random(str(turn) + q['you']['seat']).shuffle(order)
    x = rank(pilot, task, order, PRIORITY)
    pilot.memory = dict(plan=PLANS[x], turn=turn, board=current)
    return dict(plan=PLANS[x], since=turn, new=True, changes=delta)


def rank(pilot, q, order, policy):
    """One grammar-constrained vote over q['choices'], listed in `order`. Returns an index into q['choices']."""
    names = q['choices']
    prompt = {k: q[k] for k in ('you', 'opponents', 'turn', 'kind')}
    if q.get('recentAttacks'):
        prompt['recentAttacks'] = q['recentAttacks']
    prompt['options'] = [{'name': names[i], 'description': names[i]} for i in order]
    prompt['task'] = 'Reply with the exact name of your chosen option.'

    body = {
        'messages': [
            {'role': 'system', 'content': policy},
            {'role': 'user', 'content': json.dumps(prompt, separators=(',', ':'))},
        ],
        'temperature': 0,
        'max_tokens': 64,
        'cache_prompt': False,
        'chat_template_kwargs': {'enable_thinking': False},
        'grammar': 'root ::= ' + ' | '.join(json.dumps(n, ensure_ascii=False) for n in sorted(names[i] for i in order)),
    }
    answer = pilot.request('/v1/chat/completions', body)['choices'][0]['message']['content'].strip()
    return names.index(answer)
