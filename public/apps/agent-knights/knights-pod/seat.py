"""One Agent Knights seat played by a hybrid pilot.

Agent Knights (Ironsmith) runs the rules and offers every legal choice. Local calculations narrow the menu
(land drop first, no-mana mulligans, open knockout lanes) and fill in choices the model is not asked about
(blocks, mana, ordering). The model votes twice over differently ordered named menus; a split vote falls
back to a heuristic candidate."""

import random

import llm
import strategy

FAST_MANA = (
    'Sol Ring',
    'Mana Vault',
    'Mana Crypt',
    'Jeweled Lotus',
    'Lotus Petal',
    'Chrome Mox',
    'Mox Diamond',
    'Mox Opal',
    'Mox Amber',
)


class SeatPilot:
    def __init__(self, seat, name, names, commanders, cards, server=None, seed=0):
        self.seat, self.name, self.names, self.commanders, self.cards, self.server = seat, name, names, commanders, cards, server
        self.rng = random.Random(f'{seed}-{seat}')
        self.memory = None
        self.mulligans = 0
        self.journal = []

    # ---------- views ----------
    def fact(self, name):
        return self.cards.get(name) or self.cards.get(name.split(' // ')[0]) or {}

    def describe(self, o, text=True):
        f = self.fact(o['name'])
        bits = [o['name']]
        if f.get('cost'):
            bits.append(f['cost'])
        bits.append(o.get('type_line') or f.get('type', ''))
        if o.get('power') is not None:
            bits.append(f"{o['power']}/{o['toughness']}")
        if o.get('tapped'):
            bits.append('tapped')
        if o.get('counters'):
            bits.append('counters ' + ','.join(f'{k}:{v}' for k, v in o['counters'].items()))
        if text and f.get('text'):
            bits.append('- ' + f['text'])
        return ' '.join(b for b in bits if b)

    def view(self, st):
        pub = st['public']
        n = len(pub['players'])
        board = lambda s: [o for o in pub['battlefield'] if o['controller'] == s]
        me = pub['players'][self.seat]
        you = dict(
            seat=self.name,
            commander=self.commanders[self.seat],
            life=me['life'],
            hand=[self.describe(o) for o in st['hand']],
            battlefield=[self.describe(o, False) for o in board(self.seat)],
            graveyard=[o['name'] for o in me['graveyard']][-12:],
            landsInHand=sum('Land' in o['type_line'] for o in st['hand']),
        )
        opps = [
            dict(
                seat=self.names[p['seat']],
                commander=self.commanders[p['seat']],
                life=p['life'],
                handCount=p['hand_size'],
                battlefield=[self.describe(o, False) for o in board(p['seat'])],
                graveyard=[o['name'] for o in p['graveyard']][-12:],
                commanderDamageTaken={self.names[d['from_seat']]: d['damage'] for d in p['commander_damage'] if d['damage']},
            )
            for p in pub['players']
            if p['seat'] != self.seat and p['life'] > 0
        ]
        stack = [f"{s['name']} ({self.names[s['controller']]})" for s in pub['stack']]
        return dict(
            you=you,
            opponents=opps,
            turn=(pub['round'] - 1) * n + pub['turn'],
            phase=pub['phase'],
            step=pub.get('step'),
            activePlayer=self.names[pub['active_seat']] if pub.get('active_seat') is not None else None,
            **({'stack': stack} if stack else {}),
        )

    def obj(self, st, oid):
        return next((o for o in st['public']['battlefield'] if o['object_id'] == oid), None) or next(
            (o for o in st['hand'] if o['object_id'] == oid), None
        )

    # ---------- decision entry ----------
    def decide(self, st, pa):
        """Return (payload, record). The record is the private trace for this decision."""
        ch = pa['choices']
        kind = ch['kind']
        handler = getattr(self, '_' + kind, None)
        if handler is None:
            raise ValueError('No handler for ' + kind)
        out = handler(st, ch)
        if isinstance(out, dict) and 'payloads' in out:
            return self.vote(st, out)
        payload, why = out
        return payload, dict(kind=kind, route='mechanical', why=why)

    def vote(self, st, menu):
        labels, details, payloads, allowed, default = (
            menu['labels'],
            menu['details'],
            menu['payloads'],
            menu['allowed'],
            menu['default'],
        )
        labels = unique(labels)
        rec = dict(kind=menu['kind'], options=labels, allowed=allowed, default=default, filter=menu.get('reason', ''))
        if len(allowed) < 2 or self.server is None:
            pick = allowed[0] if len(allowed) == 1 else default
            rec.update(route='mechanical' if len(allowed) < 2 else 'heuristic', selection=labels[pick])
            return payloads[pick], rec
        view = self.view(st)
        goal = strategy.plan(self, dict(view, you=dict(view['you'], seat=self.name))) if view['turn'] else {}
        if goal.get('new'):
            self.journal.append(f"Plan from turn {view['turn']}: {goal['plan']}.")
        view.update(decision=menu['kind'], advice=goal.get('plan', ''))
        if menu.get('notes'):
            view['forecasts'] = {labels[i]: menu['notes'][i] for i in allowed if menu['notes'][i]}
        order = allowed[:]
        self.rng.shuffle(order)
        second = order[1:] + order[:1]
        a = llm.rank(self.server, view, labels, details, order)
        b = llm.rank(self.server, view, labels, details, second)
        if a not in allowed or b not in allowed:
            raise ValueError('Reply outside permitted actions')
        pick, route = (
            (a, 'model') if a == b else ((default, 'heuristic') if default in allowed else (allowed[0], 'first eligible'))
        )
        rec.update(route=route, votes=[labels[a], labels[b]], stable=a == b, selection=labels[pick], plan=goal.get('plan', ''))
        return payloads[pick], rec

    # strategy.plan() votes through pilot.request().
    def request(self, path, payload=None):
        return self.server.request(path, payload)

    # ---------- priority ----------
    def _priority(self, st, ch):
        acts = [a for a in ch['actions'] if a['kind'] != 'activate_mana_ability']
        idx = lambda a: {'action_index': a['index']}
        passes = [a for a in acts if a['kind'] == 'pass_priority']
        pregame = [a for a in acts if a['kind'] in ('keep_opening_hand', 'take_mulligan')]
        if pregame:
            return self.opening(st, acts)
        auto = [a for a in acts if a['kind'] in ('continue_pregame', 'begin_game')]
        if auto:
            return idx(auto[0]), 'pregame step'
        real = [a for a in acts if a['kind'] != 'pass_priority']
        if not real:
            return idx(passes[0]), 'only pass'
        pub = st['public']
        mine = pub.get('active_seat') == self.seat
        main = 'main' in (pub['phase'] or '').lower()
        stack = pub['stack']
        foreign = bool(stack) and stack[-1]['controller'] != self.seat
        if mine and main and not stack:
            lands = [a for a in real if a['kind'] in ('play_land', 'play_land_back_face')]
            if lands:
                return self.menu('Land drop', lands, st, default=0, reason='Land drop first')
            opts = real + passes
            return self.menu('Main phase action', opts, st, default=self.best_cast(opts, st))
        if foreign and passes:
            opts = real + passes
            return self.menu('Response to ' + stack[-1]['name'], opts, st, default=len(opts) - 1)
        # With lazy_priority_seats (game.LAZY_PRIORITY) Agent Knights counts on this pass: in most of these windows
        # it passes for the seat without asking (skip_lazy_priority_for in engine.rs). Keep the two in step.
        return (idx(passes[0]) if passes else idx(real[0])), 'no window worth a vote'

    def opening(self, st, acts):
        lands = sum('Land' in o['type_line'] for o in st['hand'])
        fast = any(o['name'] in FAST_MANA for o in st['hand'])
        keep = next(a for a in acts if a['kind'] == 'keep_opening_hand')
        mull = next((a for a in acts if a['kind'] == 'take_mulligan'), None)
        if mull is None:
            return {'action_index': keep['index']}, 'no mulligan offered'
        if lands == 0 and not fast and self.mulligans < 2:
            self.mulligans += 1
            return {'action_index': mull['index']}, 'No opening mana'
        default = 0 if (2 <= lands <= 5 or self.mulligans >= 2) else 1
        m = dict(
            kind=f'Opening hand with {lands} lands (mulligans so far {self.mulligans})',
            labels=['Keep', 'Mulligan'],
            details=['Keep this hand', 'Shuffle and draw a new hand'],
            payloads=[{'action_index': keep['index']}, {'action_index': mull['index']}],
            allowed=[0, 1],
            default=default,
        )
        return m

    def menu(self, kind, acts, st, default=0, reason=''):
        details = []
        for a in acts:
            card = next((o for o in st['hand'] + st['public']['battlefield'] if o['name'] in a['label']), None)
            details.append(self.describe(card) if card else '')
        labels = [a['label'] if a['kind'] != 'pass_priority' else 'Pass' for a in acts]
        return dict(
            kind=kind,
            labels=labels,
            details=details,
            payloads=[{'action_index': a['index']} for a in acts],
            allowed=list(range(len(acts))),
            default=default,
            reason=reason,
        )

    def best_cast(self, acts, st):
        best, score = len(acts) - 1, -1
        for i, a in enumerate(acts):
            if a['kind'] == 'cast_spell':
                card = next((o for o in st['hand'] if o['name'] in a['label']), None)
                mv = self.fact(card['name']).get('mv', 0) if card else 0
                if mv > score:
                    best, score = i, mv
        if score < 0:
            best = next((i for i, a in enumerate(acts) if a['kind'] == 'activate_ability'), best)
        return best

    # ---------- targeted and generic choices ----------
    def _targets(self, st, ch):
        chosen = []
        reqs = ch['requirements']
        for k, r in enumerate(reqs):
            legal = r['legal_targets'] or (r['legal_target_sets'][0] if r['legal_target_sets'] else [])
            legal = [t for t in legal if t not in chosen] or legal
            want = max(r['min_targets'], 1 if (r['max_targets'] is None or r['max_targets'] > 0) else 0)
            if k == 0 and len(legal) > 1 and want == 1 and len(reqs) == 1:
                labels = [self.target_label(st, t) for t in legal]
                return dict(
                    kind=f"Target for {ch.get('source') or ch['context']}: {r['description']}",
                    labels=labels,
                    details=['' for _ in legal],
                    payloads=[{'kind': 'targets', 'targets': [wire(t)]} for t in legal],
                    allowed=list(range(len(legal))),
                    default=self.hostile(st, legal),
                )
            ranked = sorted(legal, key=lambda t: legal.index(t) != self.hostile(st, legal))
            chosen += ranked[:want]
        return {'kind': 'targets', 'targets': [wire(t) for t in chosen]}, 'default targets'

    def target_label(self, st, t):
        if t['kind'] == 'player':
            p = st['public']['players'][t['seat']]
            return f"Player {self.names[t['seat']]} (life {p['life']})"
        o = self.obj(st, t['object_id'])
        owner = f" ({self.names[o['controller']]})" if o else ''
        return f"{t['name']}{owner}"

    def hostile(self, st, legal):
        """Heuristic default: an opponent's most expensive permanent, else the opponent with the most life."""
        best, score = 0, -1
        for i, t in enumerate(legal):
            if t['kind'] == 'object':
                o = self.obj(st, t['object_id'])
                if o and o['controller'] != self.seat and o['zone'] == 'battlefield':
                    s = 10 + self.fact(o['name']).get('mv', 0)
                    if s > score:
                        best, score = i, s
            elif t['seat'] != self.seat:
                s = st['public']['players'][t['seat']]['life'] / 100
                if s > score:
                    best, score = i, s
        return best

    def _objects(self, st, ch):
        legal = [c for c in ch['candidates'] if c['legal']]
        need = ch['min']
        top = ch['max'] if ch['max'] is not None else len(legal)
        if len(legal) > 1 and need <= 1 <= top:
            kind = ('Zur' if 'Zur the Enchanter' in (ch.get('source') or '') else 'Choose') + f": {ch['description']}"
            labels = [c['name'] for c in legal]
            details = [self.fact(c['name']).get('text', '') for c in legal]
            rest = lambda c: [x['object_id'] for x in legal if x is not c][: max(0, need - 1)]
            return dict(
                kind=kind,
                labels=labels,
                details=details,
                payloads=[{'kind': 'objects', 'object_ids': [c['object_id'], *rest(c)]} for c in legal],
                allowed=list(range(len(legal))),
                default=max(range(len(legal)), key=lambda i: self.fact(legal[i]['name']).get('mv', 0)),
            )
        return {
            'kind': 'objects',
            'object_ids': [c['object_id'] for c in legal][: max(need, min(1, top))],
        }, 'forced or multi-select'

    def _options(self, st, ch):
        legal = [o for o in ch['options'] if o['legal']]
        if len(legal) > 1 and ch['min'] <= 1 <= ch['max']:
            rest = lambda o: [x['index'] for x in legal if x is not o][: max(0, ch['min'] - 1)]
            return dict(
                kind=f"Choose: {ch['description']}",
                labels=[o['description'][:100] for o in legal],
                details=['' for _ in legal],
                payloads=[{'kind': 'options', 'indices': [o['index'], *rest(o)]} for o in legal],
                allowed=list(range(len(legal))),
                default=0,
            )
        return {
            'kind': 'options',
            'indices': [o['index'] for o in legal][: max(ch['min'], min(1, ch['max']))],
        }, 'forced or multi-select'

    def _boolean(self, st, ch):
        if not ch['can_accept']:
            return {'kind': 'boolean', 'value': False}, 'cannot accept'
        return dict(
            kind=f"Yes or no: {ch['description']}",
            labels=['Yes', 'No'],
            details=['', ''],
            payloads=[{'kind': 'boolean', 'value': True}, {'kind': 'boolean', 'value': False}],
            allowed=[0, 1],
            default=0,
        )

    # ---------- combat ----------
    def _attackers(self, st, ch):
        pub = st['public']
        opts = ch['options']
        must = [
            {'creature': o['creature']['object_id'], 'target': wire(o['valid_targets'][0])}
            for o in opts
            if o['must_attack'] and o['valid_targets']
        ]
        seats = sorted({t['seat'] for o in opts for t in o['valid_targets'] if t['kind'] == 'player'})
        labels = ['No attack']
        payloads = [{'kind': 'attackers', 'attackers': must}]
        notes = [{}]
        for s in seats:
            group = []
            for o in opts:
                c = self.obj(st, o['creature']['object_id'])
                if o['must_attack'] or not c or (c.get('power') or 0) <= 0:
                    continue
                t = next((t for t in o['valid_targets'] if t['kind'] == 'player' and t['seat'] == s), None)
                if t:
                    group.append((c, t))
            if not group:
                continue
            p = pub['players'][s]
            hits = []
            blockers = [
                b
                for b in pub['battlefield']
                if b['controller'] == s and not b['tapped'] and b.get('power') is not None and 'Creature' in b['type_line']
            ]
            for c, _ in group:
                kw = self.fact(c['name']).get('keywords', [])
                can = [
                    j
                    for j, b in enumerate(blockers)
                    if 'flying' not in kw or {'flying', 'reach'} & set(self.fact(b['name']).get('keywords', []))
                ]
                prior = (
                    next((d['damage'] for d in p['commander_damage'] if d['from_seat'] == self.seat), 0)
                    if c['is_commander']
                    else -100
                )
                hits.append(dict(damage=c['power'], blocks=can, prior=prior))
            labels.append(f"Attack {self.names[s]} (life {p['life']}, {len(blockers)} untapped blockers)")
            payloads.append(
                {'kind': 'attackers', 'attackers': must + [{'creature': c['object_id'], 'target': wire(t)} for c, t in group]}
            )
            notes.append(strategy.damage(dict(canLose=True, hits=hits), p['life']))
        allowed = list(range(len(labels)))
        reason = ''
        win = [i for i in allowed if notes[i].get('potentialKnockout')]
        if win and len(win) < len(allowed):
            allowed, reason = win, 'Open knockout lane'
        # Heuristic default: the attack with the most damage after single blocks, if any gets through.
        default = max(allowed, key=lambda i: notes[i].get('estimatedAfterSingleBlocks', 0))
        if notes[default].get('estimatedAfterSingleBlocks', 0) <= 0 and 0 in allowed:
            default = 0
        return dict(
            kind='Preferred defender for this combat',
            labels=labels,
            details=['' for _ in labels],
            payloads=payloads,
            allowed=allowed,
            default=default,
            notes=notes,
            reason=reason,
        )

    def _blockers(self, st, ch):
        me = st['public']['players'][self.seat]
        attackers = [(o, self.obj(st, o['attacker']['object_id'])) for o in ch['options']]
        attackers = [(o, a) for o, a in attackers if a]
        incoming = sum(max(0, a.get('power') or 0) for _, a in attackers)
        used = set()
        blocks = []
        open_ = []
        for o, a in sorted(attackers, key=lambda x: -(x[1].get('power') or 0)):
            if o['min_blockers'] > 1:
                open_.append((o, a))
                continue
            cands = [self.obj(st, b['object_id']) for b in o['valid_blockers'] if b['object_id'] not in used]
            safe = [b for b in cands if b and (b.get('toughness') or 0) > (a.get('power') or 0)]
            if safe:
                b = max(safe, key=lambda b: ((b.get('power') or 0) >= (a.get('toughness') or 0), -(b.get('power') or 0)))
                used.add(b['object_id'])
                blocks.append({'blocker': b['object_id'], 'attacker': a['object_id']})
                incoming -= a.get('power') or 0
            else:
                open_.append((o, a))
        for o, a in open_:
            if incoming < me['life'] or o['min_blockers'] > 1:
                break
            b = next((self.obj(st, b['object_id']) for b in o['valid_blockers'] if b['object_id'] not in used), None)
            if b:
                used.add(b['object_id'])
                blocks.append({'blocker': b['object_id'], 'attacker': a['object_id']})
                incoming -= a.get('power') or 0
        return {'kind': 'blockers', 'blockers': blocks}, f'{len(blocks)} blocks, {max(0, incoming)} damage expected'

    # ---------- mechanical choices ----------
    def _mana_payment(self, st, ch):
        return {'kind': 'mana_payment', 'action': 'auto' if ch['payable'] else 'cancel'}, 'auto mana'

    def _number(self, st, ch):
        return {'kind': 'number', 'value': ch['max'] if ch['is_x_value'] else ch['min']}, 'X at maximum' if ch[
            'is_x_value'
        ] else 'minimum'

    def _text(self, st, ch):
        names = ch.get('allowed_names') or []
        return {'kind': 'text', 'text': (names[0] if names else ch.get('initial_value') or 'Sol Ring')}, 'first allowed name'

    def _colors(self, st, ch):
        avail = ch['available_colors']
        tally = {c: 0 for c in avail}
        for o in st['hand']:
            cost = self.fact(o['name']).get('cost', '')
            for c in avail:
                sym = {'white': 'W', 'blue': 'U', 'black': 'B', 'red': 'R', 'green': 'G', 'colorless': 'C'}.get(
                    c.lower(), c[:1].upper()
                )
                tally[c] += cost.count('{' + sym + '}')
        best = sorted(avail, key=lambda c: -tally[c])
        pick = [best[0]] * ch['count'] if ch['same_color'] or len(best) < ch['count'] else best[: ch['count']]
        return {'kind': 'colors', 'colors': pick}, 'colors used by hand'

    def _order(self, st, ch):
        return {'kind': 'objects', 'object_ids': [i['object_id'] for i in ch['items']]}, 'listed order'

    def _counters(self, st, ch):
        left = ch['min_total']
        alloc = []
        for c in ch['available']:
            n = min(left, c['available'])
            if n:
                alloc.append({'index': c['index'], 'count': n})
                left -= n
        return {'kind': 'counters', 'counters': alloc}, 'minimum counters'

    def _partition(self, st, ch):
        return {'kind': 'partition', 'object_ids': []}, 'empty primary pile'

    def _proliferate(self, st, ch):
        own = [p['object_id'] for p in ch['permanents'] if (self.obj(st, p['object_id']) or {}).get('controller') == self.seat]
        return {'kind': 'proliferate', 'permanents': own, 'players': []}, 'own permanents'

    def _distribution(self, st, ch):
        ts = ch['targets']
        dist = [{'target': wire(t['target']), 'amount': ch['min_per_target']} for t in ts]
        rest = ch['total'] - ch['min_per_target'] * len(ts)
        if dist and rest > 0:
            dist[self.hostile(st, [t['target'] for t in ts])]['amount'] += rest
        return {'kind': 'distribution', 'distribution': dist}, 'weighted to one rival'


def wire(t):
    return {'kind': 'player', 'seat': t['seat']} if t['kind'] == 'player' else {'kind': t['kind'], 'object_id': t['object_id']}


def unique(labels):
    seen = {}
    out = []
    for l in labels:
        l = l[:100]
        seen[l] = seen.get(l, 0) + 1
        out.append(l if seen[l] == 1 else f'{l} ({seen[l]})')
    return out
