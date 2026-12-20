"""A Codex thread held open by another Codex process (Zero #13675) starts a new conversation instead of failing."""
import asyncio
import json
import unittest
from types import SimpleNamespace
from unittest.mock import AsyncMock, Mock, patch

import zerocollab.providers.native_adapters as native
from zerocollab.coordination.coordination_queue import WakeQueue
from zerocollab.runtime.room_runtime import RoomRuntime

BUSY = 'thread 01a1257a already has an active writer'


class FakeAppServer:
    """In-process stand-in for `codex app-server --stdio`: answers each request written to stdin."""
    def __init__(self, busy_on):
        self.stdout = asyncio.StreamReader()
        self.stdin = SimpleNamespace(write=self.write, drain=AsyncMock(), close=Mock())
        self.returncode, self.pid, self.busy_on, self.methods = None, 0, busy_on, []

    def write(self, data):
        msg = json.loads(data)
        if 'id' not in msg:
            return
        self.methods.append(msg['method'])
        self.params[msg['method']] = msg['params']
        if msg['method'] == self.busy_on:
            reply = {'id': msg['id'], 'error': {'code': -32600, 'message': BUSY}}
        elif msg['method'] == 'project/create':
            reply = {'id': msg['id'], 'result': {'project': {'id': 'zc'}}}
        else:
            reply = {'id': msg['id'], 'result': {'thread': {'id': 'new'}, 'turn': {'id': 't1'}}}
        self.stdout.feed_data((json.dumps(reply) + '\n').encode())


class CodexAdapterTests(unittest.IsolatedAsyncioTestCase):
    async def codex(self, busy_on, previous, temporary=False):
        server = self.server = FakeAppServer(busy_on)
        server.params = {}

        async def spawn(run, *args, **kwargs):
            run.process = server
            return server
        run = SimpleNamespace(previous_session=previous, automatic_tool_approvals=True, worktree='.', instructions='',
                              settings={'model': '', 'effort': ''}, manager=SimpleNamespace(cfg={'agents': {'a': {}}}),
                              name='a', channel='math', temporary_codex=temporary,
                              report_permissions=AsyncMock(), report_settings=AsyncMock())
        run.manager.channel_title = lambda channel: '#math'
        run.manager.project = None
        run.manager.activity_note = AsyncMock()
        with patch.object(native, 'spawn', spawn), patch.object(native, 'room_server', return_value={'command': 'x', 'args': []}), \
             patch.object(native, 'local_setup', return_value=None), patch.object(native, 'room_environment', return_value={}), \
             patch.object(native, 'relay_setup', return_value=({}, [])), patch.object(native, 'command', return_value=['codex']):
            await native.codex(run, 'prompt')
        return server

    async def test_new_room_thread_gets_a_project_and_title_before_the_first_prompt(self):
        keys = set()
        for _ in range(2):
            with self.assertRaises(RuntimeError):
                await self.codex('turn/start', {})
            params = self.server.params
            keys.add(params['project/create']['idempotencyKey'])
            self.assertEqual(params['project/create']['name'], 'ZeroCollab')
            self.assertEqual(params['project/create']['roots'], [])
            self.assertEqual(params['thread/start']['projectId'], 'zc')
            self.assertFalse(params['thread/start']['ephemeral'])
            self.assertEqual(params['thread/start']['cwd'], '.')
            self.assertEqual(params['thread/name/set'], {'threadId': 'new', 'name': 'ZeroCollab · #math · @a'})
            self.assertLess(self.server.methods.index('thread/name/set'), self.server.methods.index('turn/start'))
        self.assertEqual(len(keys), 1)

    async def test_test_room_has_no_persisted_thread_and_resume_keeps_its_title(self):
        for temporary in (True, False):
            with self.assertRaises(RuntimeError):
                await self.codex('turn/start', {} if temporary else {'id': 'old'}, temporary)
            params = self.server.params
            self.assertNotIn('project/create', params)
            self.assertNotIn('thread/name/set', params)
            if temporary:
                self.assertTrue(params['thread/start']['ephemeral'])
                self.assertNotIn('projectId', params['thread/start'])
            else:
                self.assertEqual(params['thread/resume']['threadId'], 'old')

    async def test_resume_refused_by_another_writer_raises_thread_busy(self):
        for busy_on in ('thread/resume', 'turn/start'):
            with self.subTest(busy_on=busy_on):
                with self.assertRaises(native.ThreadBusy):
                    await self.codex(busy_on, {'id': 'old'})

    async def test_new_thread_with_the_same_error_is_not_thread_busy(self):
        # Only a resumed thread can be held elsewhere; a fresh thread failing is a real failure.
        with self.assertRaises(RuntimeError) as caught:
            await self.codex('turn/start', {})
        self.assertNotIsInstance(caught.exception, native.ThreadBusy)


class RoomRecoveryTests(unittest.IsolatedAsyncioTestCase):
    async def test_turn_restarts_once_on_a_new_conversation_with_full_context(self):
        r = object.__new__(RoomRuntime)
        r.states = {'a': {'state': 'ready', 'provider': 'codex'}}
        r.queues = {'a': WakeQueue(maxsize=4)}
        r.running, r.deploy_held, r.approvals = {}, {}, {}
        r.paused, r.deployment = False, None
        r.goals, r.team_builder, r.decisions, r.manager_wakes, r.ready_wakes = Mock(goal=None), Mock(), Mock(), Mock(), Mock()
        r.project_room = Mock(state={'receipts': {}, 'tasks': []})
        r.host = Mock()
        r.publish_status, r.emit, r.activity_note = AsyncMock(), AsyncMock(), AsyncMock()
        r.parallel_capacity = lambda: 4
        r.turn_admission_open = lambda: True
        r.collect_diffs = AsyncMock(return_value={})
        # A resumed session gets only what is new; a new conversation needs everything.
        r.context = lambda run, changes: 'new since last turn' if run.previous_session else 'full room context'
        r.save_project = Mock()
        r.default_channel = lambda: 'general'
        r.notice_lines = {}
        r.wake_notices, r.cfg = {}, {'runtime': {}, 'agents': {}}
        r.check_room_tools = Mock()
        run = Mock(id='run', channel='general', settings={}, stop_reason='', stderr='', manager_audit=None,
                   previous_session={'id': 'old'}, stop_note='', relay_problem='')
        run.name = 'a'
        run.focus_history, run.focus_seed, run.receipts = [], None, set()
        run.created_at, run.first_output_at, run.progress = 0, None, {}
        run.started_at, run.entry, run.file_changes = 0, {'requests': []}, 0
        run.finish_message, run.publish_last = AsyncMock(), AsyncMock()
        run.steering.close = AsyncMock()
        prompts = []

        async def codex(run, prompt):
            prompts.append(prompt)
            if len(prompts) == 1:
                raise native.ThreadBusy(BUSY)
        terminate = AsyncMock()
        entry = {'channel': 'general', 'chain': 'c', 'requests': [{'human': True, 'chain': 'c', 'prompt': 'hi'}]}
        with patch('zerocollab.runtime.room_runtime.Run', return_value=run), patch('zerocollab.runtime.room_runtime.native.codex', codex), \
             patch('zerocollab.runtime.room_runtime.native.terminate', terminate), patch('zerocollab.runtime.room_runtime.native.restore_room_server'):
            await r.run_turn('a', entry)
        self.assertEqual(prompts, ['new since last turn', 'full room context'])
        self.assertEqual(run.previous_session, {})
        self.assertEqual(r.states['a']['state'], 'ready')
        r.project_room.complete.assert_called_once_with(run)
        self.assertEqual(r.activity_note.await_args.args[1], 'new conversation')
        self.assertGreaterEqual(terminate.await_count, 2)  # the busy child, then the normal end of turn
        r.host.store.add.assert_not_called()  # nothing in chat


if __name__ == '__main__':
    unittest.main()
