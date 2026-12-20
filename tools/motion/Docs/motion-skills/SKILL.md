---
name: product-demo-motion
description: Create an editable product demo and MP4 from a real application's captures, actions and brand assets using the Motion CLI or MCP.
---

# Build a product demo

Choose an observable change for the viewer to follow. Record the starting state, the action someone takes, and the result that proves the promise. Use the product's own spelling, controls and shipped logo. A supplied reference can guide the rhythm, camera movement and sound while the demonstrated app supplies the footage.

## Get the editable project

Run `zerocollab-motion launch-project --output ./my-demo`, or call `motion_launch_project(output="./my-demo")`. Choose a new directory. The result includes the React/Remotion source, blank `demo.json`, `demo.schema.json`, a local capture helper, this skill under `skills/product-demo-motion/`, and the commands for this copy. The project renders on Node.js 22.13 or later. Run `npm ci` inside it.

If the product's media is already available, the CLI can build the project in one call with `--request brief.json`. The request has two keys. `manifest` is the inner film object from the schema. `assets` maps each media name used in that object, such as `media/start.png`, to its local original. The CLI resolves relative originals against the request file. The equivalent MCP arguments are `manifest` and `assets`; use absolute paths to MCP originals. Keep the generated project with its copied media.

## Gather and direct the evidence

1. Capture the full application at its natural viewport. For a self-contained local web build, the capture helper can perform an action on a chosen selector and record the resulting view. For a hosted, desktop or mobile product, import authorized screenshots or recordings with the real before and after. The project README gives both invocations. Preserve aspect ratio.
2. Read `demo.schema.json` before authoring. Fill `product`, `headline`, `closing`, colors, `viewport` and `shots`. Put the real mark in `logo` if available. Each shot requires `id`, `kind`, `frames`, `before` and a concrete `proof` describing the evidence. Paths are relative to the exported project's `public` directory. Write the inner manifest directly to `demo.json`.
3. Establish the whole interface. Show the action with `interaction`, its captured before/after, `actionAt`, and the measured `target` rectangle. Rectangles use fractions of the source viewport in `[x, y, width, height]` order. Pair a detail shot with a visible result. Use `layers` only when separating actual interface regions explains their relationship. Allow the viewer to read the result before the close.
4. Derive the opening line and closing benefit from what viewers can verify. Match a recognizable control or shape across cuts so the audience can follow the action. Use the original logo as supplied. For music, provide a local track you can distribute and its `soundtrackCredit`.

## Render and inspect

Run `npm run validate`, then `npm run storyboard`. Look at the opening, the frame before/after the action, and the closing hold at a normal viewing size. Check the pointer against the real control, text clipping, contrast and whether the result changes on screen. Edit `demo.json` and repeat the affected check. The project's TSX and CSS support edits beyond the manifest.

Run `npm run render` for the actual MP4. Use `zerocollab-motion inspect <movie> --output ./checks` or `motion_inspect(path=..., output=...)` for decoded frames and audio measurements. Add `--reference <local-video>` if the requester supplied a reference. Deliver the playable file and editable project together.

For a still-based feature card or short JSON scene, use `motion_recipes` and `motion_compose` with the chosen recipe and its required screenshots. [Screenshot recipe examples](RECIPES.md)
