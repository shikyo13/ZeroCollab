"""The local and native paths must agree about project boundaries and tool discovery."""
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from zerocollab.providers import native_adapters as native
from zerocollab.runtime.room_runtime import execute_file_tool
from zerocollab.storage import linework


class NativePrograms(unittest.TestCase):
    def test_npm_uses_known_native_executables_not_shims(self):
        with TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            (root / 'codex.cmd').touch()
            (root / 'claude.ps1').touch()
            self.assertIsNone(native.windows_npm_binary('codex', root, 'AMD64'))
            self.assertIsNone(native.windows_npm_binary('claude', root, 'AMD64'))
            codex = root / 'node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe'
            claude = root / 'node_modules/@anthropic-ai/claude-code/bin/claude.exe'
            for program in (codex, claude):
                program.parent.mkdir(parents=True)
                program.touch()
                self.assertEqual(native.windows_npm_binary(program.stem, root, 'AMD64'), str(program))
            self.assertIsNone(native.windows_npm_binary('codex', root, 'ARM64'))
            self.assertIsNone(native.windows_npm_binary('other', root, 'AMD64'))

    def test_native_path_does_not_modify_the_parent(self):
        with patch.dict(os.environ, {'PATH': 'ordinary', 'OPENAI_API_KEY': 'omit'}, clear=True), \
                patch.object(linework, 'program', return_value=Path('/trusted/lw.exe')):
            inherited = native.agent_env()
            self.assertEqual(os.environ['PATH'], 'ordinary')
            self.assertEqual(inherited['PATH'].split(os.pathsep), [str(Path('/trusted')), 'ordinary'])
            self.assertNotIn('OPENAI_API_KEY', inherited)


@unittest.skipUnless(linework.program(), 'requires Linework')
class WorkspaceFiles(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.file = self.root / 'work area' / 'report.txt'
        self.file.parent.mkdir()
        self.file.write_bytes('Overview\r\ncafé\r\n--help\r\n'.encode())

    def call(self, name, **params):
        return execute_file_tool(self.root, name, params)

    def test_private_files_never_reach_results(self):
        for name in ('.git', '.ClAuDe', '.agents', '.env.keys', 'node_modules', '.venv', '__pycache__'):
            private = self.file.parent / name
            private.mkdir()
            (private / 'hidden.txt').write_bytes(b'Overview')
        (self.root / '.ENV.local').write_bytes(b'Overview')
        visible = str(self.file.relative_to(self.root))
        self.assertEqual(self.call('grep_search', pattern='overview', ignore_case=True), visible + ':1: Overview')
        self.assertEqual(self.call('file_glob_search', include='*.txt'), visible)
        self.assertEqual(self.call('grep_search', pattern='--help'), visible + ':3: --help')
        self.assertEqual(self.call('grep_search', pattern='café', path='work area'), visible + ':2: café')
        self.assertEqual(self.call('grep_search', pattern='not present'), 'No matches')
        self.assertEqual(self.call('grep_search', pattern='^O.*w$', literal=False), visible + ':1: Overview')
        with self.assertRaises(ValueError):
            self.call('grep_search', pattern='a', path='..')
        with self.assertRaises(ValueError):
            self.call('read_file', path='.ENV.local')

    def test_edit_and_empty_preserve_encoding_and_leave_no_part_file(self):
        path = str(self.file.relative_to(self.root))
        self.assertEqual(self.call('read_file', path=path, start_line=2, end_line=2), '2: café')
        self.call('edit_file', path=path, edits=[{'old_text': 'café', 'new_text': 'two\nthree'}])
        original = b'Overview\r\ntwo\r\nthree\r\n--help\r\n'
        self.assertEqual(self.file.read_bytes(), original)
        with patch.object(linework, '_native', return_value=None), \
                patch.object(linework, '_call', side_effect=OSError('write failed')):
            with self.assertRaises(OSError):
                linework.write(self.root, self.file, 'other', lambda root, path: Path(path))
        self.assertEqual(self.file.read_bytes(), original)
        self.call('write_file', path=path, content='')
        self.assertEqual(self.file.read_bytes(), b'')
        self.assertEqual(list(self.file.parent.iterdir()), [self.file])

    def test_edit_does_not_replace_a_concurrent_revision(self):
        read = linework.read
        def rival(path):
            old = read(path)
            path.write_bytes(b'newer work')
            return old
        with patch.object(linework, 'read', side_effect=rival):
            with self.assertRaisesRegex(ValueError, 'changed during'):
                self.call('edit_file', path=str(self.file.relative_to(self.root)),
                          edits=[{'old_text': 'Overview', 'new_text': 'Old'}])
        self.assertEqual(self.file.read_bytes(), b'newer work')

    def test_list_and_search_across_nested_paths(self):
        other = self.root / 'Mixed Case.txt'
        other.write_bytes(b'Alpha\r\nbeta\r\n')
        visible = str(self.file.relative_to(self.root))
        names = {visible, other.name}
        self.assertEqual(set(self.call('file_glob_search', include='*.txt').splitlines()), names)
        self.assertEqual(self.call('grep_search', pattern='^b.ta$', literal=False, ignore_case=True),
                         'Mixed Case.txt:2: beta')
        self.assertEqual(self.call('grep_search', pattern='^b.ta$', literal=True), 'No matches')

    def test_bounds_apply_before_preview(self):
        (self.root / 'too-large').write_bytes(b'X' * 262145)
        self.assertEqual(self.call('grep_search', pattern='XX'), 'No matches')
        self.file.write_bytes(b'hit\n' * 170)
        text = self.call('grep_search', pattern='hit', limit=4)
        self.assertEqual(text.count(': hit'), 4)
        self.assertIn('Incomplete', text)
        self.assertLessEqual(len(text), 16000)
