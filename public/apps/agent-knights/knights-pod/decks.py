"""Forge-style .dck files to Agent Knights decklists, unsupported-card substitution, and an oracle text index."""

import collections
import json
import re
from functools import lru_cache

BASICS = ('Plains', 'Island', 'Swamp', 'Mountain', 'Forest', 'Wastes')


def read_dck(path):
    """Return (name, commanders Counter, main Counter) from a Forge .dck file."""
    name = None
    zone = None
    zones = {'commander': collections.Counter(), 'main': collections.Counter()}
    for line in path.read_text('utf-8-sig').splitlines():
        line = line.strip()
        if not line or line.startswith('#'):
            continue
        if line.startswith('['):
            zone = {'[commander]': 'commander', '[main]': 'main'}.get(line.lower())
            continue
        if line.startswith('Name=') and zone is None:
            name = line[5:]
            continue
        if zone:
            m = re.match(r'(\d+)\s+(.+)', line)
            if not m:
                raise ValueError(f'{path.name}: cannot read {line!r}')
            zones[zone][m[2].split('|')[0].strip()] += int(m[1])
    return name or path.stem, zones['commander'], zones['main']


def decklist(commanders, main):
    lines = ['Commander', *[f'{n} {c}' for c, n in commanders.items()], '', 'Deck', *[f'{n} {c}' for c, n in main.items()]]
    return '\n'.join(lines) + '\n'


def unsupported(error, names):
    """Agent Knights joins unknown names with ', ', and card names contain commas, so match known names instead."""
    if 'unsupported card' not in error and 'unknown card' not in error:
        return []
    tail = error.split('unsupported card', 1)[-1]
    if ':' in tail:
        tail = tail.split(':', 1)[1]
    found = []
    for name in sorted(names, key=len, reverse=True):
        if name in tail:
            found.append(name)
            # Blank out the whole name so shorter names inside it do not match too.
            tail = tail.replace(name, '\0')
    return found


def substitute(commanders, main, bad):
    """Swap unsupported main-deck cards for the deck's most common basic land, keeping 99 cards."""
    if any(c in bad for c in commanders):
        raise ValueError('Unsupported commander: ' + ', '.join(c for c in commanders if c in bad))
    basics = collections.Counter({c: n for c, n in main.items() if c in BASICS})
    basic = basics.most_common(1)[0][0] if basics else 'Wastes'
    main = collections.Counter(main)
    swapped = {}
    for card in bad:
        if card in main and card not in BASICS:
            swapped[card] = main.pop(card)
            main[basic] += swapped[card]
    return main, swapped, basic


@lru_cache(maxsize=4)
def oracle(cards_path):
    """name -> short card facts from the Scryfall file Agent Knights uses."""
    index = {}
    for c in json.loads(open(cards_path, encoding='utf8').read()):
        faces = c.get('card_faces') or [c]
        text = ' // '.join(f.get('oracle_text', '') for f in faces)
        fact = dict(
            cost=c.get('mana_cost') or faces[0].get('mana_cost', ''),
            mv=c.get('cmc', 0),
            type=c.get('type_line', ''),
            text=re.sub(r'\s+', ' ', text)[:260],
            keywords=[k.lower() for k in c.get('keywords', [])],
        )
        index.setdefault(c['name'], fact)
        index.setdefault(c['name'].split(' // ')[0], fact)
    return index
