"""Build an isolated desktop resource tree from canonical source. Never install or deploy."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]


def include_linework(backend):
    """Optional private Windows build, from the owner's installed CLI and matching Rust source."""
    source = os.environ.get('ZEROCOLLAB_LINEWORK_SOURCE')
    if not source:
        return
    source = Path(source).resolve(strict=True)
    cli = Path(os.environ['LOCALAPPDATA']) / 'Programs/Linework/lw.exe'
    crate = source / 'crates/search/Cargo.toml'
    version = tomllib.loads(subprocess.check_output([cli, 'split', '-n', '1/1', source / 'Cargo.toml']).decode('utf-8'))['package']['version']
    if subprocess.check_output([cli, '--version'], text=True).strip() != f'lw {version}':
        raise RuntimeError('Linework source and installed executable versions differ')
    dest = backend / 'linework'
    dest.mkdir()
    # Keep all compiler intermediates out of both source trees and the installer.
    with tempfile.TemporaryDirectory(prefix='zc-rust-') as folder:
        release = Path(folder) / 'release'
        env = dict(os.environ, CARGO_TARGET_DIR=folder, CARGO_PROFILE_RELEASE_DEBUG='1',
                   CARGO_PROFILE_RELEASE_STRIP='none')
        build = subprocess.check_output(['cargo', 'build', '--release', '--locked', '--offline',
                                         '--manifest-path', crate, '--message-format=json-render-diagnostics'],
                                        env=env, text=True, encoding='utf-8')
        native = [arg for msg in map(json.loads, build.splitlines())
                  if msg.get('reason') == 'build-script-executed'
                  for path in msg['linked_paths'] for arg in ('-L', path)]
        subprocess.run(['rustc', '--edition=2021', '--crate-type', 'cdylib', '--crate-name', 'zc_linework',
                        '-C', 'opt-level=3', '-C', 'debuginfo=1', '-L', f'dependency={release / "deps"}',
                        '--extern', f'linework_search={release / "liblinework_search.rlib"}', *native,
                        '--out-dir', folder, ROOT / 'src/native/linework.rs'], check=True, env=env)
        shutil.copyfile(Path(folder) / 'zc_linework.dll', dest / 'zc_linework.dll')
    shutil.copyfile(cli, dest / 'lw.exe')
    shutil.copyfile(source / 'LICENSE', dest / 'LICENSE')


def include_room_mcp(backend):
    """Stage both locked native targets. Keep graphics and storage out of the stdio process."""
    manifest = ROOT / 'apps/native/Cargo.toml'
    name = 'zc-room-mcp.exe' if sys.platform == 'win32' else 'zc-room-mcp'
    with tempfile.TemporaryDirectory(prefix='zc-room-mcp-') as session:
        env = dict(os.environ, CARGO_TARGET_DIR=session, CARGO_PROFILE_RELEASE_STRIP='debuginfo')
        subprocess.run(['cargo', 'build', '--locked', '--release', '--no-default-features',
                        '--manifest-path', str(manifest), '--bin', 'zc-room-mcp'], env=env, check=True)
        dest = backend / 'native'
        dest.mkdir()
        shutil.copy2(Path(session) / 'release' / name, dest / name)
        subprocess.run(['cargo', 'build', '--locked', '--release', '--manifest-path', str(manifest),
                        '--bin', 'zerocollab'], env=env, check=True)
        suffix = '.exe' if sys.platform == 'win32' else ''
        shutil.copy2(Path(session) / 'release' / ('zerocollab' + suffix),
                     backend.parent / ('zerocollab-native' + suffix))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--python-root', type=Path, help='Bundled Python runtime for a distributable build')
    parser.add_argument('--production', action='store_true')
    args = parser.parse_args()
    if args.production and args.python_root is None:
        configured = os.environ.get('ZEROCOLLAB_PYTHON_HOME')
        if not configured:
            raise SystemExit('Set ZEROCOLLAB_PYTHON_HOME to the validated distributable Python runtime before packaging.')
        args.python_root = Path(configured)
    if args.python_root:
        args.python_root = args.python_root.resolve(strict=True)
        executable = args.python_root / ('python.exe' if sys.platform == 'win32' else 'bin/python')
        if not executable.is_file():
            raise SystemExit('The distributable Python runtime has no interpreter at ' + str(executable))
    resources = ROOT / 'build/desktop/resources'
    if resources.resolve() != ROOT.resolve() / 'build/desktop/resources' or resources.is_symlink() or getattr(resources, 'is_junction', lambda: False)():
        raise ValueError('Build target escapes workspace or is a link')
    if args.python_root and (args.python_root.is_relative_to(resources.resolve()) or resources.resolve().is_relative_to(args.python_root)):
        raise ValueError('Python build target overlaps its input')
    development = None
    if not args.python_root:
        python = ROOT / '.venv' / ('Scripts/python.exe' if sys.platform == 'win32' else 'bin/python')
        if not python.is_file():
            raise SystemExit('Create .venv and install the project first: python -m venv .venv; .venv/Scripts/python -m pip install -e .')
        packages = subprocess.check_output([str(python), '-c', 'import sysconfig; print(sysconfig.get_path("purelib"))'], text=True).strip()
        base = subprocess.check_output([str(python), '-c', 'import sys; print(sys._base_executable)'], text=True).strip()
        development = {'python': base, 'packages': packages}
    if resources.exists():
        shutil.rmtree(resources)
    backend = resources / 'backend'
    backend.mkdir(parents=True)
    include_linework(backend)
    if args.production or os.environ.get('ZEROCOLLAB_NATIVE_ROOM') == '1':
        include_room_mcp(backend)
    ignore = shutil.ignore_patterns('__pycache__', '*.pyc', 'node_modules')
    shutil.copytree(ROOT / 'src', backend / 'src', ignore=ignore)
    shutil.copytree(ROOT / 'apps/desktop/renderer/static', backend / 'apps/desktop/renderer/static', ignore=ignore)
    for name in ('agent-profiles', 'agent-skills'):
        shutil.copytree(ROOT / name, backend / name, ignore=ignore)
    for name in ('VERSION', 'config.toml', 'COLLABORATION.md', 'run.py', 'supervisor.py'):
        shutil.copyfile(ROOT / name, backend / name)
    for source in (ROOT / 'apps/desktop/host').glob('*.py'):
        shutil.copyfile(source, resources / source.name)
    if args.python_root:
        marker = resources / 'development.json'
        marker.unlink(missing_ok=True)
        destination = (resources / 'python').resolve()
        if not destination.is_relative_to((ROOT / 'build').resolve()) or args.python_root.is_relative_to(destination):
            raise ValueError('Python build target is unsafe or overlaps its input')
        if destination.exists():
            shutil.rmtree(destination)
        shutil.copytree(args.python_root, destination, ignore=ignore)
    else:
        (resources / 'development.json').write_text(json.dumps(development), 'utf-8')
    print('Prepared desktop resources at ' + str(resources))


if __name__ == '__main__':
    main()
