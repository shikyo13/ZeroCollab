"""Saved history must stay distinguishable from live chat and presence updates."""
import asyncio
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from contextlib import ExitStack
from pathlib import Path
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import zerocollab.api.app as app
from fastapi import WebSocketDisconnect
from zerocollab.storage.store import MessageStore


class HistoryDeliveryTests(unittest.TestCase):
    def setUp(self):
        self.stack = ExitStack()
        self.addCleanup(self.stack.close)
        root = Path(self.stack.enter_context(tempfile.TemporaryDirectory()))
        self.messages = MessageStore(str(root / 'messages.jsonl'))
        agents = Mock()
        agents.get_status.return_value = {}
        agents.runtime = None
        router = Mock()
        router.is_paused.return_value = False
        self.settings = {'channels': ['general', 'work'], 'history_limit': 'all'}
        for name, value in {'store': self.messages, 'registry': None, 'config': {},
                            'agents': agents, 'router': router,
                            'room_settings': self.settings, 'session_token': 'test',
                            'ws_clients': set(), 'runtime': None}.items():
            self.stack.enter_context(patch.object(app, name, value))

    def read_connection(self, interrupt=False, events=()):
        frames = []
        incoming = iter(events)
        class Socket:
            query_params = {'token': 'test'}
            interrupted = False
            async def accept(self): pass
            async def receive_text(self):
                event = next(incoming, None)
                if event is None:
                    raise WebSocketDisconnect()
                return json.dumps(event)
            async def send_text(socket, raw):
                event = json.loads(raw)
                frames.append(event)
                if interrupt and event['type'] == 'history' and not socket.interrupted:
                    socket.interrupted = True
                    # A normal presence update and new message arrive mid-replay.
                    await app.broadcast_status()
                    live = self.messages.add('user', 'Live message', channel='work')
                    await app.broadcast(live)
        asyncio.run(app.websocket_endpoint(Socket()))
        self.assertFalse(app.ws_clients)
        return frames

    def test_live_message_and_status_do_not_change_history_boundary(self):
        saved = [self.messages.add('user', f'Message {i}', channel='work' if i % 2 else 'general',
                                  timestamp=100 + i, _bulk=True) for i in range(205)]
        frames = self.read_connection(interrupt=True)
        batches = [f['messages'] for f in frames if f['type'] == 'history']
        self.assertEqual([len(b) for b in batches], [100, 100, 5])
        self.assertEqual([m for batch in batches for m in batch], saved)
        end = next(i for i, f in enumerate(frames) if f['type'] == 'history_complete')
        self.assertTrue(any(f['type'] == 'status' for f in frames[:end]))
        live = [f['data'] for f in frames if f['type'] == 'message']
        self.assertEqual([m['text'] for m in live], ['Live message'])
        self.assertEqual(sum(f['type'] == 'history_complete' for f in frames), 1)
        self.assertEqual(len(self.messages.get_recent(1000)), 206)

    def test_empty_history_still_completes(self):
        frames = self.read_connection()
        self.assertFalse(any(f['type'] == 'history' for f in frames))
        self.assertEqual(sum(f['type'] == 'history_complete' for f in frames), 1)

    @unittest.skipUnless(shutil.which('node'), 'Node is needed for the shipped chat composer')
    def test_composer_retains_the_original_draft_until_confirmed(self):
        subprocess.run(['node', str(Path(__file__).with_name('composer_delivery.cjs'))],
                       check=True, capture_output=True, text=True, timeout=15)

    def test_chat_acceptance_survives_reconnect_without_repeating_callbacks(self):
        observed = []
        self.messages.on_message(observed.append)
        message = {'type': 'message', 'channel': 'work', 'request_id': 'first-send', 'text': 'review it',
                   'reply_to': 0, 'attachments': [{'url': '/uploads/a.png'}]}
        for _ in range(2):
            frames = self.read_connection(events=[message])
            self.assertIn({'type': 'message_result', 'request_id': 'first-send', 'status': 'accepted'}, frames)
        self.assertEqual(len(observed), 1)
        self.assertEqual(observed[0]['reply_to'], 0)
        self.assertEqual(observed[0]['attachments'], message['attachments'])

    def test_rejection_is_correlated_and_the_draft_can_be_retried(self):
        message = {'type': 'message', 'channel': 'work', 'request_id': 'stale-chat', 'text': 'draft'}
        with patch.object(app, '_channel_refusal', return_value='Read-only chat'):
            frames = self.read_connection(events=[message])
        self.assertIn({'type': 'message_result', 'request_id': 'stale-chat', 'status': 'rejected',
                       'text': 'Read-only chat'}, frames)
        self.assertEqual(self.messages.get_recent(), [])
        self.read_connection(events=[message])
        self.assertEqual([m['text'] for m in self.messages.get_recent()], ['draft'])

    def test_replayed_clear_and_message_after_restart_preserve_newer_history(self):
        first = {'type': 'message', 'channel': 'work', 'text': 'first', 'request_id': 'before-clear'}
        clear = {**first, 'text': '/clear', 'request_id': 'clear-once'}
        other = {**first, 'channel': 'general', 'text': 'separate chat', 'request_id': 'other'}
        new = {**first, 'text': 'later addition', 'request_id': 'later'}
        self.read_connection(events=[first, other, clear, new])
        with patch.object(app, 'store', MessageStore(str(self.messages._path))) as reopened:
            frames = self.read_connection(events=[first, clear])
            self.assertFalse(any(f['type'] == 'clear' for f in frames))
            self.assertEqual([f['status'] for f in frames if f['type'] == 'message_result'], ['accepted'] * 2)
            self.assertEqual([m['text'] for m in reopened.get_recent()], ['separate chat', 'later addition'])

    def test_legacy_message_and_clear_keep_original_frames(self):
        message = {'type': 'message', 'channel': 'work', 'text': 'legacy'}
        frames = self.read_connection(events=[message, {**message, 'text': '/clear'}])
        self.assertIn({'type': 'clear', 'channel': 'work'}, frames)
        self.assertFalse(any(f['type'] == 'message_result' for f in frames))
        self.assertEqual(self.messages.get_recent(), [])

    def test_history_setting_is_applied_per_channel_without_deleting_messages(self):
        self.settings['history_limit'] = '3'
        for i in range(12):
            self.messages.add('user', f'Message {i}', channel='work' if i % 2 else 'general',
                              timestamp=100 + i, _bulk=True)
        frames = self.read_connection()
        saved = [m for f in frames if f['type'] == 'history' for m in f['messages']]
        self.assertEqual([m['id'] for m in saved], list(range(6, 12)))
        self.assertEqual(len(self.messages.get_recent(1000)), 12)


if __name__ == '__main__':
    unittest.main()
