"""Unit tests for the pure parts of Knights-Pod: python knights-pod/test_knights_pod.py"""

import collections
import unittest
from types import SimpleNamespace
from unittest import mock

import decks
import game
import llm
import strategy
from seat import SeatPilot


class DeckTests(unittest.TestCase):
    def test_unsupported_matches_whole_names_and_not_substrings(self):
        error = 'unknown or unsupported cards: Island Sanctuary, Fog Bank'
        names = {'Island', 'Island Sanctuary', 'Fog', 'Fog Bank'}
        self.assertEqual(decks.unsupported(error, names), ['Island Sanctuary', 'Fog Bank'])

    def test_unsupported_handles_commas_in_card_names(self):
        error = "unknown or unsupported card: Karn, the Great Creator"
        self.assertEqual(decks.unsupported(error, {'Karn, the Great Creator', 'Karn'}), ['Karn, the Great Creator'])
        self.assertEqual(decks.unsupported('deck is not legal', {'Fog'}), [])

    def test_substitute_keeps_deck_size_and_rejects_bad_commanders(self):
        commanders = collections.Counter({'Zur the Enchanter': 1})
        main = collections.Counter({'Island': 10, 'Fog Bank': 1, 'Counterspell': 2})
        swapped_main, swapped, basic = decks.substitute(commanders, main, ['Fog Bank', 'Counterspell'])
        self.assertEqual(basic, 'Island')
        self.assertEqual(swapped, {'Fog Bank': 1, 'Counterspell': 2})
        self.assertEqual(sum(swapped_main.values()), sum(main.values()))
        self.assertNotIn('Fog Bank', swapped_main)
        self.assertNotIn('Counterspell', swapped_main)
        with self.assertRaises(ValueError):
            decks.substitute(commanders, main, ['Zur the Enchanter'])


class ModelTests(unittest.TestCase):
    def test_match_name(self):
        names = ['Island', 'Pass']
        self.assertEqual(llm.match_name('Island', names), 'Island')
        self.assertEqual(llm.match_name('`Island`\n', names), 'Island')
        self.assertEqual(llm.match_name('island', names), 'Island')
        self.assertEqual(llm.match_name('Something else', names), 'Something else')

    def test_plan_does_not_advertise_recent_attacks(self):
        pilot = SimpleNamespace(memory=None)
        q = {
            'turn': 5,
            'you': {'seat': 'Zur', 'life': 40},
            'opponents': [{'seat': 'Opp', 'life': 40, 'handCount': 4, 'battlefield': ['a', 'b']}],
            'recentAttacks': ['Opp attacked Zur'],
        }
        with mock.patch.object(strategy, 'rank', return_value=0) as rank:
            goal = strategy.plan(pilot, q)
        self.assertEqual(goal['plan'], strategy.PLANS[0])
        task = rank.call_args.args[1]
        self.assertNotIn('recentAttacks', task)

    def test_damage_projection(self):
        hits = [
            {'damage': 2, 'blocks': [], 'prior': -100},
            {'damage': 3, 'blocks': [0], 'prior': -100},
        ]
        result = strategy.damage({'canLose': True, 'hits': hits}, 2)
        self.assertEqual(result['estimatedAfterSingleBlocks'], 2)
        self.assertTrue(result['potentialKnockout'])


class GameTests(unittest.TestCase):
    def test_fallback_covers_every_choice_kind(self):
        self.assertEqual(
            game.fallback(
                {
                    'choices': {
                        'kind': 'attackers',
                        'options': [
                            {'creature': {'object_id': 1}, 'must_attack': True, 'valid_targets': []},
                            {
                                'creature': {'object_id': 2},
                                'must_attack': True,
                                'valid_targets': [{'kind': 'player', 'seat': 1}],
                            },
                        ],
                    }
                }
            ),
            {'kind': 'attackers', 'attackers': [{'creature': 2, 'target': {'kind': 'player', 'seat': 1}}]},
        )
        self.assertEqual(
            game.fallback({'choices': {'kind': 'mana_payment', 'payable': False}}),
            {'kind': 'mana_payment', 'action': 'cancel'},
        )
        self.assertEqual(
            game.fallback({'choices': {'kind': 'colors', 'available_colors': ['white', 'blue'], 'count': 2, 'same_color': True}}),
            {'kind': 'colors', 'colors': ['white', 'white']},
        )
        self.assertEqual(
            game.fallback(
                {
                    'choices': {
                        'kind': 'colors',
                        'available_colors': ['white', 'blue', 'red'],
                        'count': 2,
                        'distinct_colors': True,
                    }
                }
            ),
            {'kind': 'colors', 'colors': ['white', 'blue']},
        )
        self.assertEqual(
            game.fallback(
                {
                    'choices': {
                        'kind': 'colors',
                        'available_colors': ['white', 'blue'],
                        'count': 3,
                        'distinct_colors': True,
                    }
                }
            ),
            {'kind': 'colors', 'colors': ['white', 'blue', 'white']},
        )
        self.assertEqual(
            game.fallback(
                {
                    'choices': {
                        'kind': 'counters',
                        'min_total': 2,
                        'available': [{'index': 0, 'available': 1}, {'index': 1, 'available': 3}],
                    }
                }
            ),
            {'kind': 'counters', 'counters': [{'index': 0, 'count': 1}, {'index': 1, 'count': 1}]},
        )
        self.assertEqual(
            game.fallback(
                {
                    'choices': {
                        'kind': 'distribution',
                        'total': 4,
                        'min_per_target': 1,
                        'targets': [{'target': {'kind': 'player', 'seat': 1}}],
                    }
                }
            ),
            {'kind': 'distribution', 'distribution': [{'target': {'kind': 'player', 'seat': 1}, 'amount': 4}]},
        )
        self.assertEqual(
            game.fallback(
                {
                    'choices': {
                        'kind': 'distribution',
                        'total': 5,
                        'min_per_target': 1,
                        'targets': [
                            {'target': {'kind': 'player', 'seat': 1}},
                            {'target': {'kind': 'player', 'seat': 2}},
                        ],
                    }
                }
            ),
            {
                'kind': 'distribution',
                'distribution': [
                    {'target': {'kind': 'player', 'seat': 1}, 'amount': 4},
                    {'target': {'kind': 'player', 'seat': 2}, 'amount': 1},
                ],
            },
        )
        self.assertEqual(game.fallback({'choices': {'kind': 'partition'}}), {'kind': 'partition', 'object_ids': []})
        self.assertEqual(
            game.fallback({'choices': {'kind': 'proliferate'}}),
            {'kind': 'proliferate', 'permanents': [], 'players': []},
        )
        self.assertEqual(
            game.fallback({'choices': {'kind': 'text', 'allowed_names': ['Thing']}}),
            {'kind': 'text', 'text': 'Thing'},
        )

    def test_all_thoughts_pages_through_the_cursor(self):
        class FakeSim:
            def __init__(self):
                self.afters = []

            def call(self, tool, **kwargs):
                assert tool == 'get_thoughts'
                self.afters.append(kwargs.get('after'))
                if kwargs.get('after') is None:
                    return {'thoughts': [1, 2], 'next': 2}
                return {'thoughts': [3], 'next': None}

        sim = FakeSim()
        self.assertEqual(game.all_thoughts(sim, 'token'), [1, 2, 3])
        self.assertEqual(sim.afters, [None, 2])


class LazyPriorityTests(unittest.TestCase):
    def priority(self, active, phase, stack, actions):
        pilot = SeatPilot(0, 'Zur', ['Zur', 'Opp'], ['Zur', 'Opp commander'], {}, server=None, seed=1)
        state = {
            'public': {
                'round': 2,
                'turn': 1,
                'phase': phase,
                'step': None,
                'active_seat': active,
                'players': [],
                'battlefield': [],
                'stack': list(stack),
            },
            'hand': [],
        }
        return pilot._priority(state, {'actions': actions})

    def actions(self):
        return [
            {'index': 0, 'kind': 'cast_spell', 'label': 'Cast Test'},
            {'index': 1, 'kind': 'pass_priority', 'label': 'Pass'},
        ]

    def test_matches_rust_skip_truth_table(self):
        passed = self.priority(1, 'first main phase', [], self.actions())
        self.assertEqual(passed[0], {'action_index': 1})
        own_top = self.priority(0, 'first main phase', [{'name': 'My Spell', 'controller': 0}], self.actions())
        self.assertEqual(own_top[0], {'action_index': 1})
        combat = self.priority(0, 'combat phase', [], self.actions())
        self.assertEqual(combat[0], {'action_index': 1})

        own_main = self.priority(0, 'first main phase', [], self.actions())
        self.assertEqual(own_main['kind'], 'Main phase action')
        foreign = self.priority(1, 'first main phase', [{'name': 'Threat', 'controller': 1}], self.actions())
        self.assertEqual(foreign['kind'], 'Response to Threat')

    def test_own_main_phase_land_drop_is_not_passed(self):
        actions = [
            {'index': 0, 'kind': 'play_land', 'label': 'Play Island'},
            {'index': 1, 'kind': 'pass_priority', 'label': 'Pass'},
        ]
        result = self.priority(0, 'first main phase', [], actions)
        self.assertEqual(result['kind'], 'Land drop')


if __name__ == '__main__':
    unittest.main()
