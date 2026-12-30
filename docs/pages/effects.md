# Effects and transitions
Change how clips look, and how one leads into the next.

## Add an effect

Open the {u:Effects} tab on the left. Drag an effect onto a clip, or select clips and double-click it. Its settings appear in the inspector's own {u:Effects} tab.

- Start with a {u:Preset}. Nearly every effect has some ready to use, and you can change anything afterwards.
- {u:More settings} shows the finer controls.
- Effects run from top to bottom. Drag one by its dotted handle to reorder it. A blur before a border looks different from a blur after it.
- The switch turns an effect off without losing its settings.
- Every number can be [animated with keyframes](#motion--animate-with-keyframes).
- To see the clip without effects or color, press {k:before}.

All {{effectcount}} are pictured, with every preset and setting, in the [effects list](#effects-list).

Effects marked {u:Heavy} need a lot of the graphics chip. If playback struggles, [lower the preview quality](#smooth-playback) while you edit. Exports always use full quality.

## Drag an effect in the picture

Many effects have handles in the picture: the light of a lens flare, the center of a zoom blur, the corners of a corner pin, or the direction and length of a shadow. Drag them instead of typing numbers. Hold **Shift** to turn in steps of 15 degrees.

The handles belong to one effect at a time. Click the target sign beside the name of an effect to show or hide them. While they are visible, the frame for moving the clip is hidden.

Handles set keyframes too. If a setting already has keyframes, dragging adds one at the playhead. That's how you make a light follow something.

## Make an effect weaker, or blend it

Every effect has these at the end of its settings:

| Setting | What it does |
| --- | --- |
| {u:Mix} | How strong the effect is. Animate it to fade an effect in or out |
| {u:Blend mode} | How the effect is laid over the picture from before it. For example, {u:Gaussian blur} with {u:Screen} makes a dreamy glow |

You can also limit an effect to a [mask](#masks).

## Save, copy and repeat effects

The menu with three lines beside the name of an effect has the rest:

- {u:Save as preset…} keeps your settings under a name. They appear in the {u:Preset} menu of that effect in every project.
- {u:Copy} and {u:Paste effect} take an effect to other clips, with its keyframes. Select several clips to paste it into all of them.
- {u:Duplicate} puts a second one behind it.
- {u:Reset} goes back to the usual settings.

## Use plug-ins from other makers

Many makers offer effects for the picture as OpenFX plug-ins, free and paid. DaVinci Resolve uses the same kind.

1. Install the plug-in with its own installer. Motion Picture Pro looks in the usual folder, `C:\Program Files\Common Files\OFX\Plugins`.
2. At the bottom of the {u:Effects} tab, choose {u:Find plug-ins…}. The first time, it takes a moment to look at every plug-in.
3. The plug-ins appear in the {u:Effects} tab in groups of their own. Drag one onto a clip like any other effect.

They work like the built-in ones: with keyframes, masks, {u:Mix}, {u:Blend mode} and your own presets. If a plug-in has a point in the picture, you can drag it.

- **It isn't in the list:** open {m:File > Plug-ins…}. {u:Files that can't be used} says why, and under {u:Folders} you can add another folder.
- **It crashes or hangs:** the editor and your project are safe, because plug-ins run on their own. The effect stays off until you click {u:Start it again}. An export stops and tells you, so that it never leaves out an effect without saying so.
- **A project from another PC:** if a plug-in is missing, its settings are kept, and the picture shows without it. Before you export, install it or turn it off.

What to expect:

- Plug-ins work on the processor here, not on the graphics chip, so they are slower than the built-in effects. If playback struggles, [lower the preview quality](#smooth-playback).
- Some paid plug-ins only start in programs that their maker supports. Try the free trial first.
- Transitions, plug-ins that need a second picture, and ones that only work on the graphics chip can't be used. Curves and on-screen controls that a plug-in draws by itself aren't shown.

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
| Look like an old home movie | Add {u:8 mm film} or {u:Old TV} |
| Blur the background like a big camera | Cut out the person with a [mask](#masks), then limit {u:Lens blur} to the rest |
| Turn a person's surroundings gray | Add {u:Keep one color} |
| Make a title shine | Add {u:Light sweep} |
| Add snow, rain or fog | Drag one from the group {u:Generate} |
| Clean up a noisy night shot | Add {u:Reduce grain}, then a little {u:Sharpen} |
| Put video on a screen in the shot | Use {u:Corner pin} |
