# Author an editable product demo

Run `zerocollab-motion guide` or call `motion_guide()` to read the installed creative skill. The portable starter uses your product's captured screens or footage, its brand assets, and a measured action that proves the change.

```powershell
zerocollab-motion launch-project --output ./my-demo
cd my-demo
npm ci
```

The returned project includes a blank `demo.json`, the full `demo.schema.json`, capture/import helpers, local fonts, a pinned Remotion project and the React source. Follow its README to capture a local app or import existing media. Complete the manifest with the actual product, copy, viewport, assets and shots.

## Bring an existing edit

Use `zerocollab-motion launch-project --request brief.json --output ./new-demo` to apply an entire edit and copy its media. The request shape is `{"manifest": {...}, "assets": {"media/start.png": "captures/start.png"}}`. The inner film object is the same one written to `demo.json`. Each referenced original must exist. Relative originals resolve against the request file. The copied file lands at `new-demo/public/media/start.png`.

The equivalent MCP call is `motion_launch_project(output=..., manifest=..., assets=...)`. Use absolute paths to MCP originals. The result includes the schema and command lines. The output is a new directory so an existing edit survives a retry.

## Check the delivered film

```powershell
npm run validate
npm run storyboard
npm run render
```

Inspect the storyboard at normal viewing size. Check that the real control changes when the pointer arrives, the crop preserves context and the result stays on screen long enough to read. Run `zerocollab-motion inspect <actual-mp4> --output ./checks` on the encoded movie. Add `--reference <local-video>` to compare pacing, sound and decoded frames with a supplied reference. Deliver the movie and the source project, including the media under `public/`.

## Screenshot scenes

For one feature or a three-state walkthrough, `zerocollab-motion recipes` returns the JSON recipes, fields and required captures. Specify a recipe and the actual screenshots in `compose --request brief.json`. It returns a saved scene and a playable HTML preview. Use `frame <scene> --storyboard` to sample the cut and `export <scene> --profile mp4` for delivery. On MCP, the equivalents are `motion_recipes`, `motion_compose`, `motion_frame`, and `motion_export`. Poll queued frame/export jobs with `motion_job_status`. [Screenshot examples](motion-skills/RECIPES.md)
