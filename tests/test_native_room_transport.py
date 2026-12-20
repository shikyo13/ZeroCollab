"""Wire parity checks for the native server. No providers, real tokens or rooms."""
import asyncio
import base64
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from zerocollab.api import room_mcp as legacy
from zerocollab.providers import native_adapters as adapters

BINARY = os.environ.get('ZEROCOLLAB_TEST_ROOM_MCP')
TEST_PNG = b'\x89PNG\r\n\x1a\nfixture'
CASES = [
    ('room_read', {}), ('room_read', {'section': 'messages', 'after_id': 23, 'query': 'É文'}),
    ('room_task', {'action': 'get', 'task_id': 'd980a198'}),
    ('room_task', {'action': 'update', 'close_reason': 'duplicate', 'wait_on': [], 'acceptance': {}}),
    ('room_update', {'kind': 'note', 'text': 'progress'}),
    ('room_update', {'kind': 'decision', 'text': 'ok', 'release_checks': {}}),
    ('room_review', {'action': 'request'}), ('room_review', {'action': 'respond', 'critical': [], 'notes': []}),
    ('room_followup', {'action': 'resolve', 'followup_ids': []}),
    ('room_followup', {'action': 'get', 'followup_ids': ['a']}),
    ('room_repository', {'path': 'example', 'reason': 'fixture'}),
    ('room_goal', {}), ('room_release', {}), ('room_release', {'action': 'stage', 'reviews': [], 'shipped_tasks': []}),
    ('room_skill', {}), ('room_team_builder', {}), ('room_team_builder', {'action': 'suggest', 'member': {'id': 'test'}}),
    ('room_decision', {}), ('room_decision', {'action': 'open', 'question': 'Try it?', 'criteria': ['latency']}),
    ('room_decision', {'action': 'reopen', 'reason': 'new result'}),
    ('room_browser', {}), ('room_browser', {'action': 'record_start', 'fps': 60, 'x': 0.0, 'max_seconds': 1.0}),
    ('room_browser', {'action': 'inspect', 'page': 'current', 'y': 0.0}),
    ('room_markup', {'image': '/uploads/t.png'}),
]


class Handler(BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def log_message(self, *args):
        pass

    def send_body(self, code, body, kind='application/json'):
        self.send_response(code)
        self.send_header('Content-Length', str(len(body)))
        self.send_header('Content-Type', kind)
        self.send_header('Set-Cookie', 'planted=must-not-be-retained')
        if code == 307:
            self.send_header('Location', '/should-not-follow')
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        body = self.rfile.read(int(self.headers['Content-Length']))
        self.server.observed.append((self.path, self.client_address[1], self.headers.get('Cookie'),
                                     self.headers.get('X-Session-Token')))
        if self.path == '/api/upload':
            self.server.upload = body
            return self.send_body(200, b'{"url":"/uploads/t.png"}')
        data = json.loads(body)
        if data['arguments'].get('query') == 'redirect':
            return self.send_body(307, b'{}')
        if data['arguments'].get('query') == 'denied':
            return self.send_body(403, b'{"error":"expired"}')
        self.server.calls.append(data)
        if data['tool'] == 'room_browser':
            return self.send_body(200, b'{"image":"/9j/","ok":true}')
        return self.send_body(200, b'{"ok":true}')

    def do_GET(self):
        self.server.downloads.append((self.path, self.headers.get('X-Session-Token')))
        self.send_body(200, TEST_PNG, 'image/png')


@unittest.skipUnless(BINARY, 'Set ZEROCOLLAB_TEST_ROOM_MCP to a built zc-room-mcp executable')
class NativeRoom(unittest.TestCase):
    def setUp(self):
        server = self.server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
        server.calls, server.observed, server.downloads = [], [], []
        thread = threading.Thread(target=server.serve_forever, args=(0.02,), daemon=True)
        thread.start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        project = tempfile.TemporaryDirectory()
        self.addCleanup(project.cleanup)
        self.temp = Path(project.name)
        self.run = SimpleNamespace(worktree=self.temp, manager=SimpleNamespace(cfg={'server': {'port': server.server_port}}),
                                   id='check-19', room_token='fixture-only')
        location = patch('zerocollab.paths.room_mcp_executable', return_value=Path(BINARY).resolve())
        location.start()
        self.addCleanup(location.stop)
        self.config = adapters.room_server(self.run)
        self.assertEqual(self.config['command'], str(Path(BINARY).resolve()))

    def execute(self, calls, prefix=()):
        req = [{'method': 'initialize', 'params': {'protocolVersion': '2025-06-18', 'capabilities': {}}},
               {'method': 'notifications/initialized'}, {'method': 'tools/list'}]
        req.extend({'method': 'tools/call', 'params': {'name': name, 'arguments': args}} for name, args in calls)
        wire = list(prefix)
        for i, item in enumerate(req):
            if i != 1:
                item['id'] = i
            wire.append(json.dumps(dict(jsonrpc='2.0', **item)))
        self.server.calls.clear()
        response = subprocess.run([self.config['command'], *self.config['args']], env={**os.environ, **self.config['env']},
                                  cwd=self.temp, input='\n'.join(wire)+'\n', capture_output=True, text=True,
                                  encoding='utf-8', timeout=15, check=True)
        self.assertNotIn('fixture-only', response.stdout + response.stderr)
        replies = [json.loads(x) for x in response.stdout.splitlines()]
        for item in replies[:len(prefix)]:
            self.assertIn('error', item)
        replies = replies[len(prefix):]
        self.assertEqual([x['id'] for x in replies], [0, *range(2, len(req))])
        legacy_tools = asyncio.run(legacy.FastMCP.list_tools(legacy.mcp))
        self.assertEqual(replies[0]['result']['instructions'], legacy.mcp.instructions)
        self.assertEqual(replies[1]['result']['tools'], [t.model_dump(mode='json', by_alias=True, exclude_none=True) for t in legacy_tools])
        self.assertEqual(self.server.calls.pop(0), {'tool':'tools_listed','arguments':{'count':14}})
        return replies[2:]

    def test_wires_match(self):
        expected = []
        with patch.object(legacy, 'call', side_effect=lambda tool, arguments, **kw: expected.append(
                dict(tool=tool, arguments=arguments)) or {'ok':True}):
            for name, args in CASES:
                getattr(legacy, name)(**args)
        replies = self.execute(CASES, ['[1,2]', '{', '42'])
        self.assertEqual(expected, self.server.calls)
        for (name,_), reply in zip(CASES, replies):
            self.assertFalse(reply['result']['isError'])
            self.assertEqual(json.loads(reply['result']['content'][0]['text']), {'ok': True})
            if name == 'room_browser':
                self.assertEqual(reply['result']['content'][1]['mimeType'], 'image/jpeg')
        self.assertEqual({entry[1] for entry in self.server.observed}, {self.server.observed[0][1]})
        self.assertTrue(all((path,cookie,token) == ('/api/runtime/coordination/check-19',None,'fixture-only')
                            for path,_,cookie,token in self.server.observed))

    def test_media(self):
        path = self.temp / 'sample.png'
        path.write_bytes(TEST_PNG)
        replies = self.execute([('room_image',{'url':'/uploads/t.png'}),('room_markup',{'image':str(path)})])
        self.assertEqual(self.server.downloads, [('/uploads/t.png',None)])
        self.assertEqual(base64.b64decode(replies[0]['result']['content'][0]['data']),TEST_PNG)
        self.assertIn(TEST_PNG,self.server.upload)
        self.assertEqual(self.server.calls[0]['arguments']['image'], '/uploads/t.png')
        path.write_bytes(b'not an image')
        self.assertTrue(self.execute([('room_markup',{'image':str(path)})])[0]['result']['isError'])
        self.assertEqual(self.server.calls, [])

    def test_boundary(self):
        replies = self.execute([('room_read',{'query':'redirect'}),('room_read',{'query':'denied'}),
                                ('room_release',{'action':'invalid'}),('room_image',{'url':'/uploads/../a.png'}),
                                ('room_task',{'action':'update','admin':True}),('undefined',{})])
        self.assertTrue(all(x['result']['isError'] for x in replies[:-1]))
        self.assertEqual(replies[-1]['error']['code'], -32602)
        self.assertEqual(len(self.server.observed),3)
        self.assertEqual(self.server.downloads, [])
        self.assertEqual(self.server.calls, [])

    def test_interrupted_config(self):
        config = self.temp / '.agents/mcp_config.json'
        config.parent.mkdir()
        config.write_text(json.dumps({'mcpServers': {'zerocollab_coordination': self.config,'mine':{'command':'my-command'}}}))
        adapters.install_antigravity_room(self.run)
        self.assertEqual(set(json.loads(config.read_text())['mcpServers']),{'mine','zerocollab_coordination'})
        adapters.restore_room_server(self.run)
        self.assertEqual(set(json.loads(config.read_text())['mcpServers']),{'mine'})
