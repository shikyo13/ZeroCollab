"""Canonical source/bundle paths; never infer them from a domain module."""
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PACKAGE = Path(__file__).resolve().parent


def room_mcp_executable():
    """Only the bundled host can supply the executable. Never search a worktree or PATH."""
    import sys
    return ROOT / 'native' / ('zc-room-mcp.exe' if sys.platform == 'win32' else 'zc-room-mcp')



DESKTOP_STATIC = ROOT / 'apps' / 'desktop' / 'renderer' / 'static'
