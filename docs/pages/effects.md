# Effects and transitions
Change how clips look, and how one leads into the next.

## Add an effect

Open the {u:Effects} tab on the left. Drag an effect onto a clip, or select clips and double-click it. Its settings appear in the inspector's own {u:Effects} tab.

- Effects run from top to bottom. Drag one by its dotted handle to reorder it. A blur before a border looks different from a blur after it.
- The switch turns an effect off without losing its settings.
- Every number can be [animated with keyframes](#motion--animate-with-keyframes).
- To see the clip without effects or color, press {k:before}.

All 33 are pictured, with every setting, in the [effects list](#effects-list).

## Affect everything at once

An **adjustment layer** applies its effects and color to every track below it. Drag it from the bottom of the {u:Effects} tab onto the track above your footage, and stretch it as long as you need.

## Copy effects to other clips

Copy a clip with {k:copy}, select the others and press {k:pasteAttr}. Choose what to paste: position, opacity, effects, color, masks or audio.

To reuse them in other projects, save a [template](#titles--save-your-own-templates).

## Add a transition

- Put the playhead on a cut and press {k:transition} for a cross dissolve.
- Or drag one from the {u:Transitions} tab onto a cut. Drop it at the start or end of a clip that touches nothing to fade from or to empty.
- Audio crossfades are at the bottom of the tab. Drag one onto a cut between audio clips to smooth it.

Click a transition on the timeline to change its length and settings, or drag its edges. Right-click to swap it for another type.

All 20 are pictured in the [transitions list](#transitions-list).

:::note
A transition overlaps two clips, so it needs spare footage past the cut. If a clip has none left, the app holds its last frame.
:::

## Common jobs

| I want to | Do this |
| --- | --- |
| Fill the sides of a vertical clip | Add {u:Background blur fill} |
| Blur a face | [Find faces](#masks--hide-faces) |
| Blur a number plate or screen | [Magic select](#masks--magic-select), then {u:Pixelate it} |
| Make a clip stand out over another | Add {u:Drop shadow} or {u:Border} |
| Clean up a noisy night shot | Add {u:Reduce grain}, then a little {u:Sharpen} |
| Put video on a screen in the shot | Use {u:Corner pin} |
