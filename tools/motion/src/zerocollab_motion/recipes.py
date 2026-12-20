"""Editable shot recipes shared by the file CLI and the stdio tools."""
from pathlib import Path
from importlib.resources import files
import json

from jsonschema import Draft202012Validator
from PIL import Image

from . import scene as schema, studio
from .authoring import layers


LAUNCH = 'launch-film'
RECIPES = {
    'feature-announcement-15s': 'Focus on one feature with a real screenshot, highlight and call to action.',
    'product-demo-30s': 'Show a request, the work, and its result with three real screenshots.',
}


def skill_dir():
    # The wheel packages the same files at their original relative paths.
    checkout = Path(__file__).resolve().parents[2] / 'Docs' / 'motion-skills'
    return checkout if checkout.is_dir() else files('zerocollab_motion.authoring_docs') / 'motion-skills'


def guide():
    source = skill_dir() / 'SKILL.md'
    return {'path': str(source), 'guide': source.read_text('utf-8')}


def template(workspace, recipe):
    if recipe == LAUNCH:
        try:
            return workspace.load('bundled:' + LAUNCH)
        except ValueError as exc:
            raise ValueError('This retired working-tree sample is unavailable. Use launch-project for a product demo.') from exc
    if not isinstance(recipe, str) or recipe not in RECIPES:
        raise ValueError('Choose a recipe: ' + ', '.join(RECIPES))
    resource = skill_dir() / 'templates' / (recipe + '.json')
    return workspace.load(json.loads(resource.read_text('utf-8')))


def shot_plan(composition):
    """Return the visual edit's cut points, ignoring sound tracks and overlay layers."""
    track = next((track for track in composition['tracks'] if track.get('kind') == 'visual'), None)
    if not track:
        return []
    fps = composition['fps']
    shots = []
    for clip in sorted(track['clips'], key=lambda clip: clip['from']):
        start = clip['from']
        mid = start + (clip['duration'] - 1) // 2
        shots.append({'shot': clip['id'], 'start_frame': start, 'duration_frames': clip['duration'],
                      'inspect_frame': mid, 'inspect_ms': schema.frame_ms(mid, fps)})
    return shots


def review_times(scene):
    if scene['version'] == 1:
        duration = scene['duration_ms']
        return [round(duration * portion) for portion in (.15, .5, .85)]
    composition = scene['compositions'][0]
    shots = shot_plan(composition)
    if not shots:
        return [0]
    if len(shots) > studio.MAX_FRAMES:
        shots = [shots[round(i * (len(shots) - 1) / (studio.MAX_FRAMES - 1))] for i in range(studio.MAX_FRAMES)]
    return [shot['inspect_ms'] for shot in shots]


def capture_slots(recipe, scene):
    if recipe == LAUNCH:
        return {'proof': 'Real product screenshot or short MP4/WebM recording. Required when changing the product name.'}
    return {asset['id']: asset['name'] for asset in scene['assets'] if asset['kind'] == 'capture'}


def catalogue(workspace):
    result = []
    for recipe, description in RECIPES.items():
        scene = template(workspace, recipe)
        comp = scene['compositions'][0]
        result.append({'recipe': recipe, 'description': description, 'format': studio.render_plan(scene),
                       'props_schema': comp['props_schema'], 'defaults': comp.get('props', {}),
                       'captures': capture_slots(recipe, scene), 'shots': shot_plan(comp)})
    return {'production': {'tool': 'motion_launch_project', 'cli': 'zerocollab-motion launch-project',
                           'description': 'Portable Remotion starter for your product, using an actual app capture, its controls and its result.'},
            'recipes': result}


def compose(engine, recipe, scene_id, props, captures):
    scene = template(engine.workspace, recipe)
    if not isinstance(scene_id, str) or not schema.ID.fullmatch(scene_id):
        raise ValueError('scene_id must start with a lowercase letter or digit and use up to 48 lowercase letters, digits or hyphens')
    properties = {} if props is None else props
    images = {} if captures is None else captures
    if not isinstance(properties, dict) or not isinstance(images, dict):
        raise ValueError('props and captures must each be JSON objects')
    comp = scene['compositions'][0]
    fields = comp['props_schema']['properties']
    unknown = sorted(properties.keys() - fields.keys())
    if unknown:
        raise ValueError('Unknown props: ' + ', '.join(unknown) + '. Choose from: ' + ', '.join(fields))
    defaults = {name: spec['default'] for name, spec in fields.items() if 'default' in spec}
    defaults.update(comp.get('props', {}))
    merged = {**defaults, **properties}
    for error in Draft202012Validator(comp['props_schema']).iter_errors(merged):
        raise ValueError(f"props.{'.'.join(map(str, error.path))}: {error.message}")
    for name, value in properties.items():
        if fields[name].get('format') == 'color' and not schema.COLOR.fullmatch(value):
            raise ValueError(f'props.{name} must be a hex color like #7EDBC7')
    slots = capture_slots(recipe, scene)
    unknown = sorted(images.keys() - slots.keys())
    if unknown:
        raise ValueError('Unknown captures: ' + ', '.join(unknown) + '. Choose from: ' + ', '.join(slots))
    needed = set(slots) - set(images)
    if recipe == LAUNCH and merged.get('product') == defaults.get('product'):
        needed.discard('proof')
    if needed:
        raise ValueError('Supply local screenshots in captures for: ' + ', '.join(sorted(needed)))
    kinds = {}
    for slot, filename in images.items():
        if not isinstance(filename, str) or not filename:
            raise ValueError(f'captures.{slot} must be a local file path')
        path = Path(filename).expanduser()
        if not path.is_file() or path.stat().st_size > studio.MAX_INLINE_ASSET_BYTES:
            raise ValueError(f'captures.{slot} must be an existing local file under 64 MiB: {path}')
        if recipe == LAUNCH and path.suffix.lower() in ('.mp4', '.webm'):
            from .analysis import probe
            info = probe(studio.ffmpeg_path(engine.workspace), path)
            if not info['video_codec'] or not info['duration']:
                raise ValueError(f'captures.{slot} needs a playable video stream')
            kinds[slot] = 'video'
            continue
        try:
            with Image.open(path) as image:
                if image.format not in ('PNG', 'JPEG', 'WEBP'):
                    raise ValueError(f'captures.{slot} needs a PNG, JPEG or WebP screenshot')
                image.verify()
        except OSError as exc:
            raise ValueError(f'captures.{slot} could not read screenshot {path}: {exc}') from exc
        kinds[slot] = 'capture'
    replaced = {slot: engine.import_asset(filename, slot, kinds[slot]) for slot, filename in images.items()}
    if recipe == LAUNCH and 'proof' in replaced:
        proof = next(layer for layer in layers(comp) if layer.get('id') == 'proof-surface')
        for key in schema.TYPE_FIELDS['ui']:
            proof.pop(key, None)
        proof.update(type='image', asset='proof', fit='contain')
        if kinds['proof'] == 'video':
            proof.update(type='video', muted=True)
        scene['assets'].append(replaced['proof'])
        medium = 'recording' if kinds['proof'] == 'video' else 'screenshot'
        scene['source'] = 'Launch film with an original motion score and a supplied product ' + medium + '.'
    else:
        scene['assets'] = [{**asset, **replaced.get(asset['id'], {})} for asset in scene.get('assets', [])]
    scene['id'] = scene_id
    scene['name'] = str(merged.get('product') or merged.get('feature') or scene_id)[:80]
    comp['props'] = merged
    return engine.workspace.load(scene)
