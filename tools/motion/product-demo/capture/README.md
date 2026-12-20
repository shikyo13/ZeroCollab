# Product capture

The file-based route accepts screenshots and local clips. No browser is started. The optional DOM route starts a fresh private headless Chromium profile and serves the supplied fixture directory on a temporary loopback address. It does not attach to your desktop, running browser or login state. Bundle the fixture’s own HTML, CSS, fonts and other static files locally. Use dedicated demo data.

## Existing screenshot pair

Paths are relative to the request. A point and rectangle are original image pixels. Result text here is an author-supplied observation. Use the original device-pixel dimensions of the screenshots.

```json
{"version":1,"viewport":{"width":1280,"height":720},"shots":[
  {"id":"save","before":"screens/before.png","after":"screens/after.png",
   "action":{"kind":"click","rect":[790,462,148,42]},"result":"Saved receipt is visible",
   "anchors":{"after":{"toolbar":[0,0,1280,76],"content":[184,76,1096,644]}}}
]}
```

```sh
node capture/capture.mjs --request screenshots.json --out evidence/screens
```

## Local recording

The capture tool decodes frames at the requested times, copies the original clip and records its hash. For a clip with a visible encoded cursor, select a film detail shot if you keep the original pointer. Provide the observed control and time when known. FFmpeg and FFprobe may be supplied via explicit executable paths.

```json
{"version":1,"viewport":{"width":1280,"height":720},"shots":[
  {"id":"save","clip":"screen-demo.mp4","beforeMs":450,"actionMs":780,"afterMs":1340,
   "action":{"kind":"click","point":[864,483]},"result":"Saved receipt is visible"}
]}
```

```sh
node capture/capture.mjs --request recording.json --out evidence/recording
```

## Disposable local product

The [included inventory request](examples/willow-request.json) opens a working [local app](examples/willow/index.html), measures a real button, dispatches the click, checks the visible acknowledgment and captures the result. A second shot can continue from the updated state. An action may be `{"kind":"fill","selector":"#search","text":"trays"}` for a standard text input. Every action needs a unique selector and an expected result selector. An optional expected text must appear in that element. An optional settle delay can account for a known animation duration.

```sh
node capture/capture.mjs --request capture/examples/willow-request.json --out evidence/willow
node capture/import-capture.mjs --receipt evidence/willow/capture.json --product "Willow Ledger" --logo capture/examples/willow/logo.svg
```

Each receipt contains relative before/after PNG paths, SHA-256 checksums, measured or author-supplied target geometry, named contextual anchors, source and provenance. Browser receipts also contain the actual dispatched pointer trajectory. Reviewed recordings include their retained source, frame selection times and checksum. Open the two PNGs before using their result as film proof. Preserve the complete receipt folder when moving between tools.

The [capture receipt JSON Schema](capture.schema.json) describes the entire v1 handoff for other tools. `dispatched-dom` means Chromium actually dispatched the interaction to a measured element. `author-supplied` identifies geometry or claims a person or external recorder supplied. `observed-dom` records the displayed selector and expected text found after the interaction. Hash differences describe the two frame files.
