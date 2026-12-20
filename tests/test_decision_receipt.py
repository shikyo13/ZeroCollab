"""room_decision submit returns a receipt, not the whole record (task 8d40ba11, Zero #17800: 54 KB per submit)."""
import json
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace

from zerocollab.coordination.decision_flow import DecisionFlow

NAMES = ['opus', 'systems', 'harness', 'backend', 'frontend', 'desktop', 'qa', 'media']


class Receipt(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.flow = DecisionFlow(SimpleNamespace())
        self.flow.path = Path(tmp.name) / 'decisions.json'
        positions = [{'id': f'p{i}', 'author': name, 'stage': 'positions', 'kind': 'position', 'round': 1,
                      'revision': 1, 'epoch': 1, 'created': 1, 'text': 'x' * 8000, 'evidence': ['e' * 500] * 8}
                     for i, name in enumerate(NAMES)]
        self.d = {'id': 'd1', 'question': 'q' * 2000, 'stage': 'critique', 'revision': 1, 'epoch': 1, 'round': 1,
                  'lead': 'opus', 'participants': list(NAMES), 'channel': 'c', 'contributions': positions,
                  'returns_used': 0, 'edits_used': 0}
        self.flow.items = [self.d]

    def test_submit_returns_a_small_receipt_naming_what_was_recorded(self):
        record = len(json.dumps(self.flow.view(self.d, reader='backend')))
        out = self.flow.submit('backend', 'd1', 'critique', 1, 1, {
            'challenges': [{'responds_to': ['p0'], 'text': 'c' * 4000}],
            'concessions': [{'responds_to': ['p1'], 'text': 'k' * 4000}]})
        self.assertGreater(record, 60000)  # what submit used to return
        self.assertLess(len(json.dumps(out)), 2000)
        self.assertEqual(len(out['recorded']), 2)
        self.assertNotIn('backend', out['owed'])
        self.assertEqual((out['stage'], out['token']), ('critique', {'id': 'd1', 'stage': 'critique', 'revision': 1, 'epoch': 1}))
        self.assertIn('Waiting on: opus', out['next'])
        self.assertNotIn('contributions', out)
        self.assertEqual(len(self.flow.get('backend', 'd1')['contributions']), 10)  # get still returns the record

    def test_restart_retains_sealed_work_but_invalidates_in_flight_turns(self):
        self.flow.runtime.project_room = SimpleNamespace(path=self.flow.path.with_name('coordination.json'))
        self.d.update(stage='positions', contributions=self.d['contributions'][:2], chain='prior', position_chains=['prior'])
        self.flow.runtime.project_room.chains = {'prior': {'turns': 4}}
        self.flow.runtime.project_room.limits = {}
        self.flow.runtime.parallel_capacity = lambda: 3
        self.flow.runtime.project_room.new_chain = lambda channel: 'reset'
        self.flow.runtime.states = {}
        self.flow.save()
        self.flow.load()
        d = self.flow.find('d1')
        self.assertTrue(d['interrupted'])
        self.assertEqual(self.flow.owed(d), NAMES[2:])
        self.assertTrue(all('text' not in c for c in self.flow.view(d)['contributions']))
        self.assertFalse(self.flow.accepts({'decision': self.flow.token(d)}))
        self.flow.runtime.paused = True
        with self.assertRaisesRegex(ValueError, 'Resume'):
            self.flow.act(d, 'continue', {})
        self.flow.runtime.paused = False
        self.flow.act(d, 'continue', {})
        self.assertEqual(d['chain'], 'prior')
        self.assertEqual(d['position_chains'], ['prior'])
        with self.assertRaisesRegex(ValueError, 'stale'):
            self.flow.submit('qa', 'd1', 'positions', 1, 1, {'text': 'late'})
        self.flow.submit('qa', 'd1', 'positions', 1, d['epoch'], {'text': 'accepted'})
        self.flow.load()
        d = self.flow.find('d1')
        self.assertEqual(self.flow.owed(d), [n for n in NAMES[2:] if n != 'qa'])
        self.flow.publish_soon = lambda _: None
        self.flow.human_message('c', 91)
        self.assertEqual(self.flow.owed(d), NAMES)
        self.assertEqual(len(d['superseded']), 3)

    def test_partial_dissent_survives_recovery_and_new_direction_resets_it(self):
        self.flow.runtime.project_room = SimpleNamespace(path=self.flow.path.with_name('coordination.json'))
        self.d.update(stage='verdicts')
        self.flow.contribute(self.d, 'opus', 'proposal', text='proposed')
        self.flow.submit('qa', 'd1', 'verdicts', 1, 1,
                         {'proposal_id': self.flow.proposal(self.d)['id'], 'verdict': 'dissent', 'reason': 'bias'})
        self.flow.load()
        d = self.flow.find('d1')
        self.assertEqual(self.flow.tally(d)['dissent'], 1)
        self.assertNotIn('qa', self.flow.owed(d))
        self.flow.pause(d, 'Reconsider', 52)
        self.assertEqual(self.flow.tally(d)['dissent'], 0)

    def test_queue_failure_has_safe_specific_guidance(self):
        self.flow.runtime.states = {'qa': {'state': 'login_required', 'detail': 'PRIVATE'}}
        self.flow.runtime.enqueue = lambda *args, **kwargs: False
        self.flow.arm = lambda d: None
        self.d['chain'] = 'pending'
        self.flow.queue(self.d, ['qa'])
        reason = self.d['turns']['qa']['detail']
        self.assertIn('Sign in', reason)
        self.assertNotIn('PRIVATE', reason)
        self.flow.runtime.states['qa']['paused'] = True
        self.flow.queue(self.d, ['qa'])
        self.assertIn('Resume this agent', self.d['turns']['qa']['detail'])

    def test_votes_do_not_replace_independent_positions_or_resolve_challenges(self):
        d, flow = self.d, self.flow
        d['participants'] = NAMES[:3]
        d['contributions'] = d['contributions'][:3]
        for row in d['contributions']:
            row['context'] = 'fresh'
        third = d['contributions'].pop()
        challenges = [flow.contribute(d, name, 'challenge', text='Check evidence')['id'] for name in d['participants']]
        d['stage'] = 'proposal'
        proposal = flow.contribute(d, 'opus', 'proposal', text='Test', answers=[])
        d['stage'] = 'verdicts'
        for name in d['participants']:
            flow.contribute(d, name, 'verdict', proposal_id=proposal['id'], verdict='agree')
        d['stage'] = 'review'
        self.assertEqual(flow.tally(d)['agree'], 3)
        self.assertEqual(flow.outcome(d), 'unresolved')
        self.assertEqual(flow.view(d)['unanswered_challenges'], challenges)
        d['contributions'].append(third)
        self.assertEqual(flow.outcome(d), 'unresolved')
        proposal['answers'] = [dict(challenge_id=key, status='accepted') for key in challenges]
        self.assertEqual(flow.outcome(d), 'agreed')
        proposal['answers'][0]['status'] = 'open'
        self.assertEqual(flow.outcome(d), 'unresolved')
        proposal['answers'][0]['status'] = 'rejected'
        third['context'] = 'prior'
        self.assertEqual(flow.outcome(d), 'unresolved')
        next(c for c in d['contributions'] if c['kind'] == 'verdict')['verdict'] = 'dissent'
        self.assertEqual(flow.outcome(d), 'dissent')

    def test_saved_discussions_survive_more_than_forty_and_restart(self):
        self.flow.runtime.project_room = SimpleNamespace(path=self.flow.path.with_name('coordination.json'))
        self.flow.items = [dict(self.d, id=str(i), stage='recorded') for i in range(50)]
        self.flow.save()
        self.flow.load()
        self.assertEqual([d['id'] for d in self.flow.items], list(map(str, range(50))))

    def test_no_token_for_a_non_participant(self):
        self.assertNotIn('token', self.flow.receipt(self.d, 'astra'))
        self.assertIn('owe a submission', self.flow.receipt(self.d, 'qa')['next'])


if __name__ == '__main__':
    unittest.main()
