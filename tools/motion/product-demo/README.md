# Product Demo Studio

Make an editable 1920 × 1080, 60 fps product film from an actual interface. A film manifest references the original product screens, observed controls and verified result. The renderer adds camera moves, a cursor, coordinated sound and a full-resolution MP4. The same project can produce films for unrelated products.

Use Node 22.13 or later. Install the pinned dependencies with `npm ci`. Install FFmpeg for contact sheets and for importing recordings or non-PNG screenshots. The first render uses Remotion’s Chromium, or pass an installed Chromium executable with `--browser <path>`. The separate fixture capture can discover local Chrome, Chromium or Edge.

## Make the included product work on screen

Run these commands from this project. The example is an interactive inventory app. Its receive button changes on-hand inventory from 18 to 30.

```sh
npm ci
npm run capture -- --request capture/examples/willow-request.json --out evidence/willow
npm run import-capture -- --receipt evidence/willow/capture.json --product "Willow Ledger" --logo capture/examples/willow/logo.svg --headline "Receive stock with one click" --closing "Received 12 units. Stock updated." --accent "#59b27f"
npm run validate
npm run storyboard -- --output outputs/first-pass
npm run studio
npm run render -- --output outputs/willow.mp4
```

Studio prints a local URL. Stop it with Ctrl+C or run the export in a separate terminal. The empty starter manifest can be populated directly. Existing authored films require a different `--manifest` or explicit `--overwrite`. Each storyboard goes into a fresh directory. The default MP4 uses H.264 video and AAC stereo. For a faster proof, append `--scale 0.5` to render.

## Use your product

1. Capture your real flow. Supply full-size before/after screenshots or an existing local recording. A disposable local web fixture can produce them by actually clicking or filling a measured control. See [capture requests](capture/README.md).
2. Import its receipt with your product name and a supplied logo. The importer copies the source media, checks hashes, preserves the provenance receipt and writes `demo.json`. Assets in the manifest are paths relative to `public/`.
3. Edit the shot order, `frames`, `target`, `actionAt`, copy and palette in the manifest. Coordinates run from 0 to 1 across the original source frame. See [shot authoring](DESIGN.md) and [the schema](demo.schema.json).
4. Render a storyboard. Read the frame immediately before the action and the frame after it. The operator should be able to identify the actual control, visibly changed state and product even without the soundtrack.
5. Render the MP4 and play it at its intended size with sound. Compare the on-screen action to the receipt. Export to a new filename while iterating.

You can select another manifest with `--manifest path/to/demo.json` on any command. The corresponding `public/` directory belongs beside that manifest. The tool supplies the included fonts automatically. To use licensed audio, provide local `soundtrack` and `soundtrackCredit` fields. Otherwise the tool synthesizes an original stereo bed, transitions and click cues from the actual timeline. It mutes source-video audio.
