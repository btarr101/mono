"""Summarize a Knights-Pod campaign folder: python knights-pod/report.py knights-pod/runs/campaign-<timestamp>"""

import collections
import csv
import json
import sys
from pathlib import Path


def report(out):
    out = Path(out)
    games = []
    routes = collections.Counter()
    zur = collections.Counter()
    fetched = collections.Counter()
    subs = collections.Counter()
    for f in sorted(out.glob('*/result.json')):
        r = json.loads(f.read_text('utf8'))
        games.append(r)
        routes.update(r.get('routes', {}))
        for cards in r.get('substitutions', {}).values():
            subs.update(cards)
        zseat = r['seating'].index('Zur') if 'Zur' in r['seating'] else None
        trace = f.parent / f'private-seat-{zseat}.jsonl'
        if zseat is None or not trace.is_file():
            continue
        for line in trace.read_text('utf8').splitlines():
            d = json.loads(line)
            k = d['kind']
            if k.startswith('Preferred'):
                zur['attack' if d.get('selection', 'No attack') != 'No attack' else 'hold back'] += 1
            elif k.startswith('Zur:'):
                fetched[d.get('selection')] += 1
            if d.get('stable') is not None:
                zur['stable votes' if d['stable'] else 'split votes'] += 1
    done = [g for g in games if g['status'] == 'complete']
    wins = collections.Counter(g['winner'] for g in done)
    summary = dict(
        games=len(games),
        complete=len(done),
        statuses=dict(collections.Counter(g['status'] for g in games)),
        wins=dict(wins),
        zur_win_rate=round(wins['Zur'] / len(done), 3) if done else None,
        average_rounds=round(sum(g['round'] for g in done) / len(done), 1) if done else None,
        decision_routes=dict(routes),
        zur_combat_and_votes=dict(zur),
        zur_fetches=dict(fetched.most_common(15)),
        substituted_cards=dict(subs.most_common(30)),
    )
    with (out / 'Games.csv').open('w', newline='', encoding='utf8') as f:
        w = csv.writer(f)
        w.writerow(['seed', 'status', 'winner', 'reason', 'round', 'seconds', 'seating', 'errors'])
        for g in games:
            w.writerow(
                [
                    g['seed'],
                    g['status'],
                    g.get('winner'),
                    g.get('reason'),
                    g.get('round'),
                    g.get('seconds'),
                    ' / '.join(g['seating']),
                    g.get('errors'),
                ]
            )
    stats = dict(summary=summary, games=games)
    (out / 'findings.json').write_text(json.dumps(stats, indent=2, ensure_ascii=False), 'utf8')
    return stats


if __name__ == '__main__':
    print(json.dumps(report(sys.argv[1])['summary'], indent=1, ensure_ascii=False))
