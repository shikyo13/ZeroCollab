"""The media tool owns recording transport probes and encoding, never live capture."""
import asyncio
import json
import math
import os
from pathlib import Path
import re
import subprocess
from . import studio, recording_transport as transport
from .browser import WindowsBrowserProcess
from .render import atomic_bytes


async def encode_take(request, workspace, *, check_cancel=lambda: None):
    folder = Path(request['folder']).resolve(strict=True)
    if not folder.is_dir():
        raise ValueError('Recording spool must be a directory')
    receipt = folder / 'record-result.json'
    try:
        result = await _encode_spool(request, workspace, folder, check_cancel)
    except Exception as exc:
        atomic_bytes(receipt, json.dumps({'error': str(exc)[:500]}).encode())
        raise
    atomic_bytes(receipt, json.dumps(result).encode())
    return result


async def _encode_spool(request, workspace, folder, check_cancel):
    samples, fps, duration = request['samples'], request['fps'], request['duration_ms']
    if type(fps) is not int or fps not in (30, 60) or not isinstance(duration, (int, float)) or not 0 < duration <= 120000:
        raise ValueError('Recording requires 30/60 fps and a duration up to 120 seconds')
    if not samples or len(samples) > 30000:
        raise ValueError('Recording sample count is invalid')
    for at, name in samples:
        if not isinstance(at, (int, float)) or not math.isfinite(at) or not re.fullmatch(r'[0-9]{8}\.jpg', name):
            raise ValueError('Invalid recording timestamp or spool filename')
        if not (folder / name).is_file():
            raise ValueError('Recording sample is missing')
    binary = studio.ffmpeg_path(workspace)
    await asyncio.to_thread(transport.probe_transport, binary)
    check_cancel()
    await asyncio.to_thread(transport.concat_file, folder, samples, duration, fps)
    frames = max(1, math.ceil(duration * fps / 1000))
    destination = folder / 'clip.partial.webm'
    args = transport.encode_args(binary, folder, fps, frames, destination)
    proc = WindowsBrowserProcess(args, priority_class=subprocess.BELOW_NORMAL_PRIORITY_CLASS) if os.name == 'nt' else await asyncio.create_subprocess_exec(*args)
    try:
        waiter = asyncio.create_task(proc.wait())
        while not waiter.done():
            check_cancel()
            await asyncio.wait({waiter}, timeout=.1)
        code = await waiter
        check_cancel()
        if code:
            raise ValueError(f'FFmpeg failed while encoding the recording (exit {code})')
        actual = transport.encoded_frames(folder)
        if actual != frames or not destination.is_file():
            raise ValueError(f'Recording encode failed ({code}; {actual}/{frames} frames)')
        return {'path': str(destination), 'frames': actual, 'bytes': destination.stat().st_size}
    finally:
        if proc.returncode is None:
            proc.kill()
            await proc.wait()
        if hasattr(proc, 'close_handles'):
            proc.close_handles()
