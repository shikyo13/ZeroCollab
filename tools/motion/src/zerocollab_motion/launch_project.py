"""Materialize a portable Remotion project with the supplied product's actual evidence."""
import json
import ntpath
from pathlib import Path, PurePosixPath, PureWindowsPath
import shutil
import tempfile

from jsonschema import Draft202012Validator

from .recipes import skill_dir


def template_dir():
    checkout = Path(__file__).resolve().parents[2] / 'product-demo'
    if (checkout / 'project-files.txt').is_file():
        return checkout
    return Path(__file__).resolve().parent / 'launch_template'


def media_path(value):
    if not isinstance(value, str) or not value:
        raise ValueError('A product media path must be a relative filename under public/')
    path = PurePosixPath(value)
    if ('\\' in value or ':' in value or path.is_absolute() or '..' in path.parts
            or not path.parts or path.parts[0] == 'public'
            or any(ntpath.isreserved(part) if hasattr(ntpath, 'isreserved') else PureWindowsPath(part).is_reserved()
                   for part in path.parts)):
        raise ValueError(f'Use a relative media path under public/, such as media/before.png: {value}')
    return path


def export_project(workspace, output=None, manifest=None, assets=None, *, source_dir=None):
    template = template_dir()
    schema = json.loads((template / 'demo.schema.json').read_text('utf-8'))
    if manifest is not None:
        for error in Draft202012Validator(schema).iter_errors(manifest):
            location = '.'.join(map(str, error.path)) or 'manifest'
            raise ValueError(f'{location}: {error.message}')
    if assets is not None and not isinstance(assets, dict):
        raise ValueError('assets must map relative public filenames to local originals')
    folder = Path(output).expanduser().resolve() if output else workspace.directory / 'product-demo'
    if folder.exists():
        raise ValueError(f'Project already exists: {folder}. Choose a new output directory to preserve the edit.')
    folder.parent.mkdir(parents=True, exist_ok=True)
    # The wheel and exported starter share an allowlist. Local build and capture
    # directories can contain private material unrelated to the starter.
    patterns = (template / 'project-files.txt').read_text('utf-8').splitlines()
    with tempfile.TemporaryDirectory(dir=folder.parent) as scratch:
        stage = Path(scratch) / 'project'
        stage.mkdir()
        for pattern in patterns:
            for source in template.glob(pattern):
                if source.is_file():
                    target = stage / source.relative_to(template)
                    target.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(source, target)
        skill = stage / 'skills' / 'product-demo-motion'
        skill.mkdir(parents=True)
        for name in ('SKILL.md', 'RECIPES.md'):
            (skill / name).write_bytes((skill_dir() / name).read_bytes())
        for name, original in (assets or {}).items():
            target = stage / 'public' / media_path(name)
            if not isinstance(original, str) or not original:
                raise ValueError(f'assets.{name} needs a path to an existing media file')
            source = Path(original).expanduser()
            if not source.is_absolute():
                source = (Path(source_dir) if source_dir is not None else Path.cwd()) / source
            if not source.is_file():
                raise ValueError(f'Cannot find supplied asset {name}: {source}')
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
        if manifest is not None:
            entrypoints = [manifest.get('logo'), manifest.get('soundtrack')] + [
                shot.get(key) for shot in manifest['shots'] for key in ('before', 'after')]
            for entry in filter(None, entrypoints):
                if not (stage / 'public' / media_path(entry)).is_file():
                    raise ValueError(f'Missing film media {entry!r}. Supply its local original in assets.')
            (stage / 'demo.json').write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + '\n',
                                             encoding='utf-8')
        stage.rename(folder)
    return {'format': 'remotion', 'project': str(folder), 'manifest': str(folder / 'demo.json'),
            'manifest_schema': str(folder / 'demo.schema.json'), 'schema': schema, 'source': str(folder / 'src'),
            'guide': str(folder / 'README.md'), 'capture': str(folder / 'capture' / 'capture.mjs'),
            'skill': str(folder / 'skills' / 'product-demo-motion' / 'SKILL.md'),
            'run_from': str(folder), 'setup': 'npm ci', 'validate': 'npm run validate',
            'storyboard': 'npm run storyboard', 'render': 'npm run render'}
