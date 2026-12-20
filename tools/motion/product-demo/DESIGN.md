# Shot authoring

Start by writing one supported product promise and the visible change that proves it. Choose a workflow meaningful to the person using the product. Keep the original full interface available during planning, including its navigation and neighboring controls.

**Establish.** Show the supplied workspace with its actual product identity. Frame one short line of readable copy beside it. The `product`, `headline`, `closing`, `logo`, `accent`, `background` and `ink` fields set the film’s identity. An absent logo leaves a text lockup.

**Interaction.** Name the actual control. The camera moves toward its measured rectangle. An animated pointer arrives at the target, with its click at `actionAt`. At that frame the renderer switches from `before` to `after`. An imported clip can supply the action in continuous footage. Use `startFrame` in 60 fps composition frames and optional `speed` for a clip. If the recorded cursor is already visible, use the detail shot with its target and the original footage to keep a single pointer.

**Layers.** Choose two to five real, preferably disjoint screen regions. The renderer splits those areas from the same workspace pixels, raises them in perspective and puts them back into their original places. A layer can have a short functional label. Use this shot when the relationship between those elements helps explain the product.

**Detail.** Show the actual result. A useful target is the updated quantity, confirmation, diff, saved item or completed review. Keep surrounding interface visible enough to establish where the result lives.

**Close.** Return to a real product view with an outcome that the captured flow supports. Provide the original product mark when available.

A shot’s `proof` field names the evidence used to create it. It is authoring metadata. The importer writes the recorded result, provenance, source receipt ID and frame hashes. Keep every proof tied to the assets it describes.

## Geometry and timing

All position data uses the original viewport. A rectangle is `[left, top, width, height]` divided by source width and height. A point is `[x, y]` in the same normalized 0–1 space. For a button at x=600, y=400, 160×48 in a 1280×720 recording, use `[0.46875, 0.555556, 0.125, 0.066667]`. At 60 fps, 180 frames last three seconds. `actionAt` is local to the shot.

The storyboard samples the actual observed before/after states around each interaction. A single still cannot show motion timing or audio. Review the final encoded MP4 for pointer arrival, cut timing, typography, sound balance and whether a new viewer could perform the same task.

## Replacing footage

Keep `demo.json`, `public/product/`, and the source capture receipt together. New product footage can have a different viewport, crop, target location or result. Run a fresh capture and replace the shot’s source and geometry together. The importer refuses changed source hashes so a prior target cannot silently migrate onto a different product screenshot.
