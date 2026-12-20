# Screenshot scene recipes

`motion_recipes()` returns the current dimensions, frame clock, cut list, inspection times, editable fields and media slots. The equivalent CLI command is `zerocollab-motion recipes`.

| Recipe | Material | Edit |
| --- | --- | --- |
| `feature-announcement-15s` | One local screenshot named `feature-shot`. | A title introduces the feature, a box points out its location, and a closing line tells the viewer where to find it. Position `box_x` and `box_y` in the 1920×1080 composition and check the proof frame. |
| `product-demo-30s` | Three local screenshots named `ask-shot`, `work-shot` and `result-shot`. | Show the request, the action and a visible result. Customize the opening promise, request, result and closing copy. Edit individual layer text in the saved scene for additional shot-specific captions. |

For one feature, a compact request file is enough:

```json
{
  "recipe": "feature-announcement-15s",
  "scene_id": "listing-detail",
  "props": {
    "label": "Guide",
    "feature": "Listing details",
    "benefit": "See the start time beside the listing.",
    "cta": "Select a listing",
    "box_x": 1280,
    "box_y": 480
  },
  "captures": {"feature-shot": "C:/Media/guide.png"}
}
```

Run `zerocollab-motion compose --request brief.json --workspace ./film`, then `zerocollab-motion frame project:listing-detail --storyboard --workspace ./film`. For product-demo-30s, supply all three captures. For any recipe, keep originals available through the final export. The contact sheet shows cut interiors; use additional frames around entries, interactions and exits before accepting the result.
