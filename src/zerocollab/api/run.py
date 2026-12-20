"""Private desktop renderer mounting and internal release-rehearsal server."""

import argparse
import hashlib
import os
import asyncio
import secrets
import sys
import threading
import time
import logging
import re
from pathlib import Path

# Ensure the project directory is on the import path
from zerocollab.paths import ROOT
sys.path.insert(0, str(ROOT))


class SessionLogFilter(logging.Filter):
    def filter(self, record):
        def redact(value):
            return re.sub(r"(?i)([?&]token=)[^\s\"']+", r"\1[redacted]", value) if isinstance(value, str) else value
        record.msg = redact(record.msg)
        if isinstance(record.args, tuple):
            record.args = tuple(redact(value) for value in record.args)
        return True


# Every same-origin /static link in index.html, with its optional query string.
# Only root-relative links: the path must start right after a quote, '(', '=' or whitespace,
# so an external URL that merely contains /static/ is left alone.
STATIC_LINK = re.compile(r"(?<=[\"'(=\s])(?P<path>/static/[^\"'\s?#)]+)(?:\?(?P<query>[^\"'\s#)]*))?")


def versioned_assets(html, build_id):
    """Stamp every /static link with ?v=<build id>: hand-written tags (zerocollab-product-1, -sweep-1,
    ...) are replaced, untagged links gain one, and any other query parameter is kept."""
    def stamp(match):
        kept = [p for p in (match['query'] or '').split('&') if p and not p.startswith('v=')]
        return match['path'] + '?' + '&'.join(kept + [f'v={build_id}'])
    return STATIC_LINK.sub(stamp, html)


def static_build_id(static_dir):
    """A short fingerprint of the static files, taken once at startup. Installing a release restarts
    the room, so each release gets new asset URLs and a browser can't keep running an old copy."""
    digest = hashlib.sha256()
    for path in sorted(p for p in Path(static_dir).rglob('*') if p.is_file()):
        digest.update(path.relative_to(static_dir).as_posix().encode() + b'\0')
        digest.update(path.read_bytes())
    return digest.hexdigest()[:12]


def revalidated_static_files():
    """StaticFiles that tell the browser to check back (ETag / Last-Modified, usually a 304) before
    reusing a stored copy, instead of serving it from cache by heuristic freshness."""
    from fastapi.staticfiles import StaticFiles

    class RevalidatedStaticFiles(StaticFiles):
        async def get_response(self, path, scope):
            response = await super().get_response(path, scope)
            response.headers['Cache-Control'] = 'no-cache'
            return response
    return RevalidatedStaticFiles


def mount_desktop(app, static_dir, *, session_token):
    """Serve Electron's renderer. Its private session header gates '/', and trusted preload supplies API access.
    No session token is embedded in HTML or exposed through the deprecated browser frontend."""
    if session_token is not None and not (isinstance(session_token, str) and session_token):
        raise ValueError('session_token must be a non-empty string, or None for a token-free page')
    from fastapi.responses import HTMLResponse
    from fastapi import Request

    static_dir = Path(static_dir)
    build_id = static_build_id(static_dir)

    @app.get("/")
    async def index(request: Request):
        if not session_token or not secrets.compare_digest(request.headers.get('x-session-token', ''), session_token):
            return HTMLResponse('<!doctype html><title>ZeroCollab Desktop</title><p>Open ZeroCollab in its desktop application.</p>',
                                status_code=403, headers={'Cache-Control': 'no-store'})
        # Read index.html fresh each request so changes take effect without restart.
        html = versioned_assets((static_dir / "index.html").read_text("utf-8"), build_id)
        # X-ZeroCollab-Room lets Start-Room recognise the room now that the page carries no token marker.
        headers = {"Cache-Control": "no-store", "X-ZeroCollab-Room": "1"}
        if request.headers.get('x-zerocollab-native') == '1':
            # Match the desktop's same-room network boundary in the Rust WebView.
            port = request.scope['server'][1]
            headers['Content-Security-Policy'] = (
                "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; "
                f"connect-src 'self' ws://127.0.0.1:{port}; img-src 'self' data: blob:; "
                "media-src 'self' blob:; worker-src 'self' blob:; font-src 'self' data:; "
                "frame-ancestors 'none'; object-src 'none'; base-uri 'none'; form-action 'self'")
            headers['Referrer-Policy'] = 'no-referrer'
        return HTMLResponse(html, headers=headers)

    app.mount("/static", revalidated_static_files()(directory=str(static_dir)), name="static")
    return build_id


def _parse_args():
    parser = argparse.ArgumentParser(
        description="Start ZeroCollab (web UI + MCP server).",
        epilog="Flags override config.toml for this invocation. The same flags "
               "are also accepted by wrapper.py and wrapper_api.py so a launcher "
               "can isolate per-project instances by passing matching values to "
               "each process.",
    )
    parser.add_argument("--data-dir",      default=None, help="Override server.data_dir (path)")
    parser.add_argument("--port",          default=None, help="Override server.port (int)")
    parser.add_argument("--mcp-http-port", default=None, help="Override mcp.http_port (int)")
    parser.add_argument("--mcp-sse-port",  default=None, help="Override mcp.sse_port (int)")
    parser.add_argument("--upload-dir",    default=None, help="Override images.upload_dir (path)")
    parser.add_argument("--allow-network", action="store_true",
                        help="Allow binding to non-localhost hosts (with confirmation).")
    return parser.parse_args()


# The data-folder lease, held for this process's whole life; the OS releases it if the process dies.
_writer = None
# The desktop app reads this assignment from the installed run.py and supervisor.py (as text, never by
# running them) and opens a web room's data only when both declare it: older files ignore the lease.
ROOM_WRITER_PROTOCOL = 1
APP_NAMES = {'desktop': 'the ZeroCollab desktop app', 'web': 'another ZeroCollab web room'}


def handback_notice(kind):
    """The announcement when the room opens Stopped because the other app used this data last."""
    return (f"Room opened stopped: {APP_NAMES.get(kind, kind)} used this room since the web room last ran, "
            "so nothing queued there runs here on its own.")


def _take_room_writer(data_dir, handoff):
    """The web room's lease on its data folder: the supervisor's, duplicated into this process and named on
    stdin, or its own when started directly. Exits with plain text when the desktop app or another room
    holds the folder. Returns (lease, kind of the other app to open Stopped for, or None)."""
    import zerocollab.runtime.room_writer as room_writer
    try:
        if handoff.get("room_writer"):
            # The supervisor holds the folder across restarts and decides whether its first room opens Stopped.
            return room_writer.adopt_room_writer(data_dir, handoff["room_writer"], kind="web"), handoff.get("start_stopped")
        lease = room_writer.open_room_writer(data_dir, kind="web")
    except room_writer.RoomInUse as exc:
        owner = exc.owner or {}
        who = APP_NAMES.get(owner.get("kind"), "another program")
        pid = f" (PID {owner['pid']})" if isinstance(owner.get("pid"), int) else ""
        sys.exit(f"Error: {data_dir} is in use by {who}{pid}. Quit it, then start the web room again.")
    except (OSError, ValueError, RuntimeError) as exc:
        # A damaged owner record, a handle for another folder, or no lease support on this system: never start unleased.
        sys.exit(f"Error: could not take ownership of {data_dir} ({exc}). Nothing was started.")
    previous = (lease.previous or {}).get("kind")
    return lease, previous if previous not in (None, "web") else None


def _publish_cli_homes(data_dir):
    """Under the writer lease: name the Codex and Claude homes this room's agents sign in with, so the desktop
    app can confirm it shares them (cli_homes.py, desktop b23dbef7). Paths only; no home is opened. When they
    can't be named, the old marker goes too, so the desktop app reads missing rather than a stale match; if it
    can't be removed either, the room doesn't start (desktop 8e8f91ea B1)."""
    import zerocollab.providers.cli_homes as cli_homes
    try:
        cli_homes.write_marker(data_dir, cli_homes.effective_homes())
    except (OSError, ValueError) as exc:
        logging.getLogger(__name__).warning("CLI home marker not written: %s", exc)
        try:
            (Path(data_dir) / cli_homes.MARKER_FILENAME).unlink(missing_ok=True)
        except OSError as stale:
            sys.exit(f"Error: could not record or clear the CLI home marker in {data_dir} ({stale}). Nothing was started.")


def main():
    if os.environ.get('ZC_REHEARSAL') != '1':
        raise SystemExit('The web frontend is deprecated. Start ZeroCollab Desktop with npm start.')
    for name in ("uvicorn.error", "uvicorn.access"):
        logging.getLogger(name).addFilter(SessionLogFilter())
    logging.basicConfig(
        level=logging.INFO,
        format="%(asctime)s [%(name)s] %(levelname)s: %(message)s",
        datefmt="%H:%M:%S",
    )

    # Parse flags for --help support; the actual env propagation happens via
    # the shared config_loader.apply_cli_overrides helper so run.py and the
    # wrappers use identical extraction logic.
    _parse_args()

    from zerocollab.runtime.config_loader import apply_cli_overrides, load_config
    apply_cli_overrides()

    config_path = ROOT / "config.toml"
    if not config_path.exists():
        print(f"Error: {config_path} not found")
        sys.exit(1)

    config = load_config(ROOT)
    # Absolute data and upload folders, the same ones the supervisor and the desktop app name.
    from zerocollab.runtime.config_loader import pin_room_paths
    paths = pin_room_paths(config, ROOT)

    # --- Security: the UI token (in memory only) ---
    # The supervisor generates it and hands it over on stdin with the browser-session hashes, so it is
    # never in a file, a log or an environment variable an agent could inherit. Started by hand, the room
    # makes its own. The page never carries it: browsers sign in through a launch code (ui_sessions).
    import zerocollab.api.ui_sessions as ui_sessions
    handoff = ui_sessions.read_handoff(sys.stdin)
    session_token = handoff.get("ui_token") or secrets.token_hex(32)
    port = int(config.get("server", {}).get("port", 8300))
    browser_sessions = ui_sessions.BrowserSessions(port, handoff.get("session_hashes"))

    # --- One writer per data folder (room_writer.py) ---
    # Before anything writes: the web room and the desktop app never run on the same data at once.
    global _writer
    _writer, start_stopped = _take_room_writer(paths["data"], handoff)
    _publish_cli_homes(paths["data"])

    # Configure the FastAPI app (creates shared store)
    from zerocollab.api.app import app, configure, set_event_loop, store as _store_ref
    configure(config, session_token=session_token, sessions=browser_sessions)
    import zerocollab.api.app as room_app
    from zerocollab.runtime.room_runtime import install
    runtime = install(room_app)
    # Host handover bridge (desktop f0ef18fa): built after install(), which installs the deployment host. Its exit
    # request is graceful: Uvicorn stops serving, runs lifespan shutdown and so runtime.close(), never runtime.stop().
    from zerocollab.runtime.host_handover import HostHandover
    server_box = {}

    def request_exit():
        server = server_box.get('server')
        if server is None:
            raise RuntimeError('The web server has not started; the handover cannot request its exit')
        server.should_exit = True

    runtime.handover = HostHandover(runtime, ROOT, request_exit)
    runtime.start_stopped = handback_notice(start_stopped) if start_stopped else None

    # Share stores with the MCP bridge
    from zerocollab.api.app import store, room_settings, registry, router as app_router, agents as app_agents
    import zerocollab.api.mcp_bridge as mcp_bridge
    mcp_bridge.store = store
    mcp_bridge.room_settings = room_settings
    mcp_bridge.registry = registry
    mcp_bridge.config = config
    mcp_bridge.router = app_router
    mcp_bridge.agents = app_agents

    # Enable cursor persistence across restarts
    data_dir = paths["data"]
    mcp_bridge._CURSORS_FILE = data_dir / "mcp_cursors.json"
    mcp_bridge._load_cursors()

    # Start MCP servers in background threads
    http_port = config.get("mcp", {}).get("http_port", 8200)
    sse_port = config.get("mcp", {}).get("sse_port", 8201)
    mcp_bridge.mcp_http.settings.port = http_port
    mcp_bridge.mcp_sse.settings.port = sse_port

    if os.environ.get('ZC_REHEARSAL') != '1':
        threading.Thread(target=mcp_bridge.run_http_server, daemon=True).start()
        threading.Thread(target=mcp_bridge.run_sse_server, daemon=True).start()
    time.sleep(0.5)
    logging.getLogger(__name__).info("MCP streamable-http on port %d, SSE on port %d", http_port, sse_port)

    mount_desktop(app, ROOT / "apps/desktop/renderer/static", session_token=session_token)

    # Capture the event loop for the store→WebSocket bridge
    @app.on_event("startup")
    async def on_startup():
        set_event_loop(asyncio.get_running_loop())
        await runtime.start()

    @app.on_event("shutdown")
    async def on_shutdown():
        await runtime.close()

    # Run web server
    import uvicorn
    host = config.get("server", {}).get("host", "127.0.0.1")
    port = config.get("server", {}).get("port", 8300)

    # --- Security: warn if binding to a non-localhost address ---
    if host not in ("127.0.0.1", "localhost", "::1"):
        print(f"\n  !! SECURITY WARNING — binding to {host} !!")
        print("  This exposes ZeroCollab to your local network.")
        print()
        print("  Risks:")
        print("  - No TLS: traffic (including session token) is plaintext")
        print("  - Anyone on your network can sniff the token and gain full access")
        print("  - With the token, anyone can @mention agents and trigger tool execution")
        print("  - If agents run with auto-approve, this means remote code execution")
        print()
        print("  Only use this on a trusted home network. Never on public/shared WiFi.")
        if "--allow-network" not in sys.argv:
            print("  Pass --allow-network to start anyway, or set host to 127.0.0.1.\n")
            sys.exit(1)
        else:
            print()
            try:
                confirm = input("  Type YES to accept these risks and start: ").strip()
            except (EOFError, KeyboardInterrupt):
                confirm = ""
            if confirm != "YES":
                print("  Aborted.\n")
                sys.exit(1)

    print(f"\n  ZeroCollab")
    print(f"  Web UI:  {browser_sessions.origin}")
    print(f"  MCP HTTP: http://{host}:{http_port}/mcp  (Claude, Codex)")
    print(f"  MCP SSE:  http://{host}:{sse_port}/sse   (Gemini)")
    print(f"  Data:    {data_dir}")
    print(f"  Agents auto-trigger on @mention")
    if handoff.get("ui_token"):
        print("\n  Open the room from the tray or Start-Room; it signs this browser in.\n")
    elif sys.stdout.isatty():
        # Started by hand in a terminal: a single-use sign-in link, printed only here. Output that goes to a
        # file (an older supervisor's log) gets no link, because agents can read those files.
        print(f"\n  Sign in (single use, valid {ui_sessions.CODE_SECONDS} s): "
              f"{browser_sessions.origin}/launch#code={browser_sessions.mint()}\n")
    else:
        print("\n  No sign-in link is written to logs. Open the room with: python supervisor.py open\n")

    # No per-message deflate: the room is served on this machine, and compressing every broadcast for
    # every browser tab cost about a quarter of the event loop (py-spy on 0.12.28, task f91a332e).
    # An explicit Server (the same as uvicorn.run) so the host handover can ask it to exit gracefully.
    server = server_box['server'] = uvicorn.Server(
        uvicorn.Config(app, host=host, port=port, log_level="info", ws_per_message_deflate=False))
    server.run()


if __name__ == "__main__":
    main()
