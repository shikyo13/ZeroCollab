"""Extraction boundaries: queue ownership, cancellation and file-only previews."""
import asyncio
import json
from pathlib import Path
import tempfile
import unittest

from zerocollab_motion.engine import Engine
from zerocollab_motion.jobs import Cancelled


class EngineChecks(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.engine = Engine(self.folder.name)

    async def asyncTearDown(self):
        await self.engine.close()
        self.folder.cleanup()

    async def test_portable_starter_checks_assets_before_publishing_the_project(self):
        from zerocollab_motion.launch_project import export_project
        root = Path(self.folder.name)
        fill = {'product': 'Example', 'headline': 'Open the item', 'closing': 'Item open',
                'accent': '#286246', 'ink': '#222222', 'background': '#eeeeee', 'viewport': [640, 480],
                'shots': [{'id': 'item', 'kind': 'detail', 'frames': 60, 'before': 'screens/item.svg',
                           'proof': 'The detail pane shows the selected item.'}]}
        output = root / 'project'
        with self.assertRaisesRegex(ValueError, 'Missing film media'):
            export_project(self.engine.workspace, output, fill)
        self.assertFalse(output.exists())
        original = root / 'item.svg'
        original.write_text('<svg xmlns="http://www.w3.org/2000/svg" width="640" height="480"/>', 'utf-8')
        result = export_project(self.engine.workspace, output, fill, {'screens/item.svg': original.name}, source_dir=root)
        self.assertEqual(json.loads(Path(result['manifest']).read_text('utf-8')), fill)
        self.assertEqual((output / 'public/screens/item.svg').read_bytes(), original.read_bytes())
        self.assertTrue(Path(result['skill']).is_file())
        self.assertFalse((output / 'node_modules').exists())
        with self.assertRaisesRegex(ValueError, 'already exists'):
            export_project(self.engine.workspace, output)

    async def test_cancel_joins_owner_before_admitting_next_job(self):
        entered, cancelled, cleanup, second_entered = (asyncio.Event() for _ in range(4))
        async def first(job, check):
            entered.set()
            try:
                while True:
                    check()
                    await asyncio.sleep(.01)
            finally:
                cancelled.set()
                await cleanup.wait()
        async def second(job, check):
            second_entered.set()
            return {'ok': True}
        one = self.engine.start('frame', first)
        await asyncio.wait_for(entered.wait(), 2)
        two = self.engine.start('frame', second)
        with self.assertRaisesRegex(ValueError, 'generation'):
            self.engine.cancel(one['id'], one['generation'] + 1)
        self.engine.cancel(one['id'], one['generation'])
        await asyncio.wait_for(cancelled.wait(), 2)
        self.assertFalse(second_entered.is_set())
        cleanup.set()
        with self.assertRaises(Cancelled):
            await self.engine.wait(one)
        self.assertTrue((await self.engine.wait(two))['result']['ok'])
        self.assertEqual(self.engine.status(one['id'])['phase'], 'cancelled')

    async def test_close_cancels_queued_work_without_running_it(self):
        entered = asyncio.Event()
        async def first(job, check):
            entered.set()
            while True:
                check()
                await asyncio.sleep(.01)
        async def forbidden(job, check):
            self.fail('Queued job ran during shutdown')
        one = self.engine.start('frame', first)
        await asyncio.wait_for(entered.wait(), 2)
        two = self.engine.start('frame', forbidden)
        await self.engine.close()
        self.assertIsNone(self.engine.jobs.active)
        self.assertEqual(self.engine.status(one['id'])['phase'], 'cancelled')
        self.assertEqual(self.engine.status(two['id'])['phase'], 'cancelled')

    async def test_preview_is_a_self_contained_file(self):
        result = await self.engine.wait(self.engine.preview('bundled:check-moves'))
        path = Path(result['result']['path'])
        self.assertTrue(path.is_relative_to(Path(self.folder.name)))
        html = path.read_text('utf-8')
        self.assertIn('Content-Security-Policy', html)
        self.assertIn('zm-scene', html)
        self.assertNotIn('127.0.0.1', html)

    async def test_parallel_asset_imports_preserve_both_registry_entries(self):
        root = Path(self.folder.name)
        inputs = [root / 'first.png', root / 'second.png']
        for index, path in enumerate(inputs):
            path.write_bytes(bytes([index]))
        await asyncio.gather(*(asyncio.to_thread(self.engine.import_asset, path, 'asset-' + str(index))
                               for index, path in enumerate(inputs)))
        rows = json.loads((root / 'assets.json').read_text('utf-8'))
        self.assertEqual({Path(row['path']) for row in rows.values()}, set(inputs))

    async def test_invalid_imports_do_not_create_registry_entries(self):
        with self.assertRaisesRegex(ValueError, 'Supply an asset id'):
            self.engine.import_asset('sample.png', None)
        with self.assertRaisesRegex(ValueError, 'Asset kind must be'):
            self.engine.import_asset('sample.png', 'sample', 'font')
        self.assertFalse((Path(self.folder.name) / 'assets.json').exists())

    async def test_compose_all_recipes_from_catalogue_and_save_playable_previews(self):
        from PIL import Image
        from zerocollab_motion import recipes
        from zerocollab_motion.authoring import layers
        screenshot = Path(self.folder.name) / 'capture.png'
        Image.new('RGB', (160, 90), '#abc337').save(screenshot)
        for entry in recipes.catalogue(self.engine.workspace)['recipes']:
            key = entry['recipe']
            captures = {slot: str(screenshot) for slot in entry['captures']}
            props = {'product': 'Guide'} if 'product' in entry['defaults'] else {'feature': 'Show details'}
            result = await self.engine.compose(key, 'draft-' + key, props=props, captures=captures)
            scene = self.engine.workspace.load(result['scene'])
            self.assertEqual(json.loads(Path(result['source_path']).read_text('utf-8')), scene)
            self.assertIn('data:image/png;base64,', Path(result['preview']['path']).read_text('utf-8'))
            self.assertEqual(len(result['review_times_ms']), len(result['shots']))
            self.assertGreater(len(result['shots']), 2)
            if key == 'launch-film':
                proof = next(layer for layer in layers(scene['compositions'][0]) if layer['id'] == 'proof-surface')
                self.assertEqual((proof['type'], proof['asset']), ('image', 'proof'))
                self.assertNotIn('scripted handoff', scene['source'])

    async def test_custom_product_requires_proof_and_existing_draft_survives_a_retry(self):
        with self.assertRaisesRegex(ValueError, 'captures for: proof'):
            await self.engine.compose('launch-film', 'launch', props={'product': 'Guide'})
        with self.assertRaisesRegex(ValueError, 'Unknown props'):
            await self.engine.compose('launch-film', 'launch', props={'typo': 'Guide'})
        result = await self.engine.compose('launch-film', 'launch')
        original = Path(result['source_path']).read_bytes()
        with self.assertRaisesRegex(ValueError, 'already exists'):
            await self.engine.compose('launch-film', 'launch', props={'closing': 'New cut.'})
        self.assertEqual(Path(result['source_path']).read_bytes(), original)
        self.assertEqual(len(list((Path(self.folder.name) / 'outputs').iterdir())), 1)
