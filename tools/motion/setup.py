"""Read the same production file list used when exporting an editable project."""
from pathlib import Path

from setuptools import setup


root = Path(__file__).resolve().parent
patterns = (root / 'product-demo/project-files.txt').read_text('utf-8').splitlines()
setup(exclude_package_data={'zerocollab_motion': ['kit/scenes/launch-film.json']}, package_data={
    'zerocollab_motion.launch_template': ['project-files.txt', *patterns],
    'zerocollab_motion': ['kit/**/*', 'kit/*'],
    'zerocollab_motion.authoring_docs': [
        'AUTHORING.md', 'motion-scene-v2.md', 'motion-audio.md', 'motion-jobs.md', 'motion-render2.md',
        'motion-skills/SKILL.md', 'motion-skills/RECIPES.md', 'motion-skills/templates/*.json',
    ],
})
