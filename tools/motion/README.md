# ZeroCollab Motion

An independent Python tool for scene authoring, previews, frame rendering, video/audio export, media inspection and browser-recording encoding. It requires no ZeroCollab app, room, UI token or agent runtime. The CLI and stdio MCP server share one engine and job lifecycle.

## Install

Install this directory in a separate Python 3.11+ environment:

```powershell
python -m venv .venv
.venv\Scripts\python -m pip install .
.\.venv\Scripts\Activate.ps1
```

The portable Remotion project requires Node.js 22.13 or later. Run `npm ci` inside the exported project for its locked dependencies. The separate Python scene renderer uses an installed Chromium browser. Encoded-file inspection uses FFmpeg on PATH or an explicit `--ffmpeg <executable>`. The wheel includes the production starter, capture helpers, JSON scenes, fonts and licenses.

## Make a film

Run `zerocollab-motion guide` or call `motion_guide()` from an MCP client to read the installed creative skill. It returns the guide and its local path, including after a wheel installation outside the checkout.

Create the editable project for your own product. Use its capture/import helpers and `demo.schema.json` to fill the blank `demo.json` with actual footage, a verified action and the resulting state.

```powershell
zerocollab-motion launch-project --output ./film
cd film
npm ci
# Supply your product media and fill demo.json, then run:
npm run validate
npm run storyboard
npm run render
```

Use `launch-project --request brief.json --output ./film` to supply the manifest and original assets in one call. Inspect the output MP4 using `zerocollab-motion inspect <file> --output ./checks`. The separate `recipes` and `compose --request brief.json` commands support screenshot-based JSON scenes. [Authoring guide](Docs/AUTHORING.md)

## CLI

```powershell
zerocollab-motion list --workspace D:\Media\demo
zerocollab-motion validate scene.json
zerocollab-motion save scene.json --workspace D:\Media\demo
zerocollab-motion preview project:my-scene --workspace D:\Media\demo
zerocollab-motion frame scene.json --at-ms 0 --at-ms 500
zerocollab-motion frame scene.json --at-frame 239 --at-frame 240
zerocollab-motion export scene.json --profile webm --ffmpeg C:\Tools\ffmpeg.exe
zerocollab-motion inspect D:\Media\clip.webm --ffmpeg C:\Tools\ffmpeg.exe
zerocollab-motion import-asset D:\Media\image.png --asset-id hero --kind image
```

Commands emit JSON containing actual artifact paths, or a JSON error on stderr and a failing exit code. `--output` selects an output root; each job gets a unique child directory. The default workspace is `.zerocollab-motion`; saved scenes live in `scenes/`, outputs in `outputs/`. `bundled:<id>`, `project:<id>` and explicit scene-file paths are accepted. `get` returns scene JSON. `patch --request request.json` accepts `{ "scene": "path-or-reference", "ops": [...] }` using JSON Patch and returns a validated copy. `save --scene-id new-id` copies a scene; overwriting requires `--overwrite`.

`import-asset` returns a scene asset record with a file reference and SHA-256; the source stays in place. Its explicit registry belongs to the tool workspace. Old `/uploads/` scene references require `--asset-dir`. For CLI request bodies, `--request -` reads stdin. The tool does not read an app file registry or room credentials. Link finished files through the app's ordinary attachment/file-reference features.

Local voice synthesis remains optional. Configure `<workspace>/voices/registry.json` with explicit worker Python/model paths; see [audio reference](Docs/motion-audio.md). Without those dependencies, silent scenes and supplied audio files remain usable; voice scenes return a tool error.

## MCP

Run `zerocollab-motion-mcp --workspace D:\Media\demo --ffmpeg C:\Tools\ffmpeg.exe`, or `zerocollab-motion mcp` with the same options. Configure that executable and argv in any stdio MCP client. No network daemon is required. If the client restricts PATH/Windows environment discovery, pass `--browser <absolute-Chromium-executable>` (or configure `ZEROCOLLAB_MOTION_BROWSER` in its server environment).

Start with `motion_guide` and `motion_launch_project`. The project tool accepts an optional film manifest and local originals, and returns the copy's paths, schema and commands. For screenshot-based JSON scenes, use `motion_recipes`, `motion_compose` with a named recipe, and `motion_frame(storyboard=true)`. Queued jobs return an id and generation to poll or cancel. [Agent authoring skill](Docs/motion-skills/SKILL.md)

## Optional desktop recording adapter

Use `zerocollab-motion import-take path/to/clip.webm --scene-id walkthrough --workspace D:\Media\demo` to turn a completed room recording and its adjacent `sidecar.json` into an editable scene. MCP clients can call `motion_import_take` with the same file and scene ID. The resulting `project:walkthrough` preserves the recorded viewport and frame rate. Input events add a cursor layer and `camera.follow`; remove the composition’s `camera` field for the original full view. A take without input events uses the full view automatically. Keep the original clip available for future renders.

The app retains live project-browser capture and input privacy. It invokes this CLI only when recording is requested. Configure the app's local TOML with an explicit argv list, for example:

```toml
[tools.motion]
command = ["C:\\Tools\\Motion\\.venv\\Scripts\\zerocollab-motion.exe", "--ffmpeg", "C:\\Tools\\ffmpeg.exe"]
```

Otherwise the app looks for `zerocollab-motion` on PATH (or a separately installed Python package). A missing tool disables recording encoding with an actionable error; core app startup, chat, board and team do not depend on it. `record_cancel` cancels capture/encoding. Closing/resizing the browser cancels its take. `record-probe` verifies transport support. `record-encode --request request.json` accepts `{ "folder": "absolute-spool-directory", "samples": [[0, "00000000.jpg"]], "fps": 30, "duration_ms": 100 }`. The capture adapter owns final publication; the encoder returns `clip.partial.webm` plus `record-result.json`.

## Source and checks

`src/zerocollab_motion/kit/` owns renderer TypeScript/JavaScript and bundled assets. Run `npm ci` and `npm run build:core` here to rebuild the core. The optional `adapters/zerocollab/` snapshot adapter consumes an explicit product checkout: `npm run build:product-adapter -- <checkout>`. It only builds the included scripted product demo bundle; ordinary tool installation and rendering have no app-source dependency.

Run `python -m unittest discover -s tests`. Set `ZEROCOLLAB_TEST_FFMPEG` to an explicit encoder to include native audio tests. Earlier design/room-Motion contracts under `Docs/` are historical references; this README and the CLI/MCP schemas describe the extracted interface.
