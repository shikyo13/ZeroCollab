"""Use the installed Linework Rust engine inside the local file-tool boundary.

The room supplies flags and scopes. Model text is data, never an option, command
line, executable, redirection or destination. Native agents also get lw on PATH.
"""
import ctypes
from functools import lru_cache
import json
import os
from pathlib import Path
import subprocess
import tempfile

from zerocollab.paths import ROOT


def program():
    if os.name != 'nt':
        return None
    # Never discover a program from the model's cwd or project PATH entries.
    bundled = ROOT / 'linework' / 'lw.exe'
    local = Path(os.environ.get('LOCALAPPDATA', '')) / 'Programs/Linework/lw.exe'
    for candidate in (bundled, local):
        if candidate.is_absolute() and candidate.is_file():
            return candidate
    return None


# The DLL can read and create staging files. No handles, workspace contents
# or project identifiers are cached across calls. ctypes releases the GIL.
@lru_cache(maxsize=1)
def _load_native(path):
    try:
        dll = ctypes.CDLL(str(path))
        find = dll.zc_lw_find_v1
        find.argtypes = [ctypes.c_char_p] * 3 + [ctypes.c_uint32, ctypes.c_void_p, ctypes.c_size_t]
        find.restype = ctypes.c_ssize_t
        piece = dll.zc_lw_piece_v1
        piece.argtypes = [ctypes.c_char_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_size_t]
        piece.restype = ctypes.c_ssize_t
        return find, piece
    except (OSError, AttributeError):
        return None


def _native():
    return _load_native(ROOT / 'linework' / 'zc_linework.dll')


def _embedded(path, query, exclude, flags):
    native = _native()
    if not native:
        return None
    output = ctypes.create_string_buffer(524288)
    size = native[0](str(path).encode(), query.encode(), exclude.encode(), flags, output, len(output))
    if not 0 <= size <= len(output):
        return None
    fields = output[:size].decode('utf-8', 'replace').split('\0')
    if flags == 4 and not fields[-1]:
        return ({'path': str(path / entry)} for entry in fields[:-1])
    if fields[-1] or len(fields) % 3 != 1:
        raise ValueError('Incomplete result from Linework')
    return ({'path': str(path / fields[i]), 'line': int(fields[i + 1]), 'text': fields[i + 2]}
            for i in range(0, len(fields) - 1, 3))


def _call(exe, args, data=b''):
    try:
        result = subprocess.run([str(exe), *args], input=data, capture_output=True,
                                creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0), timeout=20)
    except subprocess.TimeoutExpired as exc:
        raise ValueError('Linework timed out. Narrow the search path or query.') from exc
    if result.returncode != 0 and not (result.returncode == 1 and args[0] == 'find'):
        raise ValueError('Linework could not complete the operation. Check the path and search syntax.')
    return result.stdout, result.stderr


def read(path):
    """Small approved UTF-8 inputs only. Preserve mixed newlines for exact edits."""
    size = path.stat().st_size
    if size > 262144:
        raise ValueError('File exceeds 256 KiB limit')
    if native := _native():
        target = ctypes.create_string_buffer(max(size, 1))
        if native[1](str(path).encode(), 0, target, size) != size:
            raise ValueError('File unavailable or changed during the read')
        return target[:size].decode('utf-8')
    exe = program()
    data = _call(exe, ['split', '-n', '1/1', str(path)])[0] if exe else path.read_bytes()
    if len(data) > 262144:
        raise ValueError('File exceeds 256 KiB limit')
    return data.decode('utf-8')


def revision(path):
    try:
        st = path.stat()
    except FileNotFoundError:
        return None
    return st.st_dev, st.st_ino, st.st_mtime_ns, st.st_size


_ANY = object()


def write(root, path, content, check, expected=_ANY):
    """Stage a complete file on its destination volume. Leave the original on errors."""
    data = content.encode('utf-8')
    if len(data) > 262144:
        raise ValueError('Content exceeds 256 KiB limit')
    if check(root, str(path)) != path:
        raise ValueError('Destination changed before the write')
    if expected is _ANY:
        expected = revision(path)
    if path.exists() and (not path.is_file() or not os.access(path, os.W_OK)):
        raise ValueError('File is not writable')
    with tempfile.TemporaryDirectory(dir=path.parent) as directory:
        tmp = Path(directory) / 'out-aa'
        if native := _native():
            if native[1](str(tmp).encode(), 1, ctypes.c_char_p(data), len(data)) != len(data):
                raise OSError('Could not stage project file')
        elif data and (exe := program()):
            _call(exe, ['split', '-b', '262145', '-j', '1', '-', str(tmp.parent / 'out-')], data)
        else:
            tmp.write_bytes(data)
        if tmp.stat().st_size != len(data) or check(root, str(path)) != path:
            raise ValueError('File changed while preparing the write')
        if os.name != 'nt' and path.exists():
            tmp.chmod(path.stat().st_mode & 0o777)
        if revision(path) != expected:
            raise ValueError('File changed during the edit. Read it again before retrying.')
        os.replace(tmp, path)


def search(exe, root, path, name, params, private, check):
    # Exclude even hidden / ignored private trees before walking, then validate
    # every returned path against the same policy as an explicit file read.
    omit = sorted(private | {'.env.*', 'node_modules', '.venv', '__pycache__'})
    exclude = '!**/{' + ','.join(omit) + '}'
    flags = ['--hidden', '--no-ignore', '--iglob', exclude, '--iglob', exclude + '/**',
             '--budget', '524288']
    limit = max(1, min(100, int(params.get('limit', 100))))
    rows = None
    listing = name == 'file_glob_search'
    if listing:
        pattern = params.get('include', '*')
        if not isinstance(pattern, str) or not pattern or len(pattern) > 1024:
            raise ValueError('Provide a file glob under 1025 characters')
        args = ['files', '-0', *flags, '--', str(path)]
        rows = _embedded(path, '', exclude, 4)
    else:
        query = params.get('pattern', '')
        if not isinstance(query, str) or len(query) > 4096 or '\x00' in query or '\n' in query:
            raise ValueError('Use a single-line search pattern of up to 4096 characters')
        args = ['find', '--json', '-n', '--crlf', '--max-filesize', '262144', *flags]
        literal = params.get('literal', True)
        if literal:
            args.append('-F')
        if query:
            mode = int(bool(params.get('ignore_case'))) | (0 if literal else 2)
            rows = _embedded(path, query, exclude, mode)
        if params.get('ignore_case'):
            args.append('-i')
        args += ['--regexp=' + query, '--', str(path)]
    truncated = False
    if rows is None:
        raw, diagnostics = _call(exe, args)
        truncated = bool(diagnostics)
        records = raw.decode('utf-8').split('\0' if listing else '\n')
        rows = ({'path': r} if listing else json.loads(r) for r in records if r)
    output = []
    checked = {}
    for row in rows:
        if 'summary' in row:
            truncated |= row['summary']['cut_short']
            continue
        filename = row['path']
        if filename not in checked:
            entry = Path(filename)
            try:
                safe = check(root, filename)
                if not entry.is_absolute() or entry.is_symlink() or safe != entry or not safe.is_relative_to(path):
                    continue
                relative = safe.relative_to(root)
            except (OSError, ValueError):
                continue
            if listing and not relative.match(pattern):
                continue
            checked[filename] = relative
        relative = checked[filename]
        if len(output) == limit:
            truncated = True
            break
        output.append(str(relative) if listing else f"{relative}:{row['line']}: {row['text'][:300]}")
    text = '\n'.join(output)
    if truncated or len(text) > 16000:
        return text[:15900] + '\n[Incomplete results. Narrow the path or pattern.]'
    return text or 'No matches'
