"""Reconnect a moved repository using Git's reciprocal linked-worktree records."""
from pathlib import Path

from zerocollab.storage.project_registry import _same_path, repository_root


def _gitdir(worktree):
    text = (worktree / '.git').read_text(encoding='utf-8').strip()
    if not text.startswith('gitdir:'):
        raise ValueError(f'Unrecognized worktree link in {worktree}')
    return (worktree / text.removeprefix('gitdir:').strip()).resolve()


def _registered_worktrees(runtime, repo):
    root = runtime.data / 'worktrees' / runtime.identity
    keyed = root / repo['key']
    found = set()
    for tree in keyed.glob('*'):
        if not tree.is_dir():
            continue
        if (tree / '.git').is_file():
            found.add(tree)
        elif any(tree.iterdir()):
            raise ValueError(f'The retained worktree at {tree} has lost its Git link. Restore its .git file to reconnect it.')
    # Before multi-repository support, agent worktrees lived directly under the project ID.
    for marker in root.glob('*/.git'):
        if marker.is_file() and _same_path(_gitdir(marker.parent).parent.parent, Path(repo['path']) / '.git'):
            found.add(marker.parent)
    return sorted(found)


def check_links(runtime, repo, candidate, *, reconnect=False):
    """Check the candidate owns each retained worktree before changing a single Git link."""
    from zerocollab.runtime.room_runtime import git
    common = (candidate / git(candidate, 'rev-parse', '--git-common-dir')).resolve()
    worktrees = _registered_worktrees(runtime, repo)
    # A prior interrupted repair may already have reconnected legacy links to the new root.
    if reconnect:
        worktrees = sorted(set(worktrees + _registered_worktrees(runtime, {**repo, 'path': str(candidate)})))
    if reconnect and not worktrees and not _same_path(candidate, repo['path']):
        raise ValueError('No retained Git worktree identifies this folder. Restore the original repository at its saved path, or use Change repository.')
    repair = []
    for tree in worktrees:
        old = _gitdir(tree)
        registration = common / 'worktrees' / old.name
        backlink = registration / 'gitdir'
        if not backlink.is_file() or not _same_path(registration / backlink.read_text(encoding='utf-8').strip(), tree / '.git'):
            raise ValueError(f'This repository does not own the retained worktree at {tree}. Choose the original repository with its Git worktree records.')
        if not _same_path(old, registration):
            if not reconnect:
                raise ValueError(f'The Git link for {tree} needs to be reconnected.')
            repair.append(tree)
    if repair:
        git(candidate, 'worktree', 'repair', *map(str, repair))
        for tree in repair:
            if not _same_path(tree / git(tree, 'rev-parse', '--git-common-dir'), common):
                raise ValueError(f'Git could not reconnect the worktree at {tree}.')


def issues(runtime, repos):
    problems = {}
    for repo in repos:
        try:
            candidate = repository_root(repo['path'])
            check_links(runtime, repo, candidate)
        except (OSError, RuntimeError, ValueError) as exc:
            problems[repo['key']] = str(exc)
    return problems
