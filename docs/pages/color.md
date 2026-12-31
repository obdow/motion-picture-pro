# Color
Correct, match and style the picture.

Open the {u:Color} workspace with {k:wColor} and select a clip.

![The Color workspace: looks on the left, scopes on the right, controls below](shot:color)

New to grading? Follow [Get a film look](#film-look) first.

## The controls

**{u:Adjust}** has the basics: exposure, contrast, temperature and saturation. {u:Vibrance} boosts dull colors more than strong ones.

**Color wheels** tint {u:Shadows}, {u:Midtones} and {u:Highlights} separately. {u:Offset} shifts everything. Drag the dot toward a color, and hold Shift for fine control. The slider below each wheel makes that range brighter or darker. Double-click a wheel to reset it.

**Curves** give the most control. Click to add a point and drag it. Right-click a point to remove it. The menu has:

- {u:All}, {u:Red}, {u:Green} and {u:Blue} for brightness and color balance
- {u:Hue / saturation} to make one color stronger or weaker
- {u:Hue / hue} to turn one color into another
- {u:Brightness / saturation} to take color out of shadows or highlights

## Scopes

Your screen can mislead you. Scopes don't.

| Scope | Shows |
| --- | --- |
| {u:Waveform} | Brightness across the picture. 0 is black, 100 is white |
| {u:RGB parade} | The same for red, green and blue. Good for spotting a color cast |
| {u:Vectorscope} | Hue and strength of color. Skin of any tone falls near the diagonal line |
| {u:Histogram} | How much of the picture is dark, medium or bright |

## Match one shot to another

1. Select the shot that looks right. Press {u:Match} and choose {u:Use this shot as the reference}.
2. Select the shots to change.
3. Press {u:Match} again and choose {u:Match selected shots to the reference}, or {u:Match gently (half strength)}.

It compares three moments from each clip and builds a set of curves, which you can still adjust. Any grade already on those shots is replaced, so match first and style afterward. It works best when the shots show similar things. A beach won't match a cellar.

## Change one color

Make a gray sky blue, or calm a red jacket, without touching the rest.

1. Under {u:Color selections}, press {u:Add}.
2. Press {u:Pick from picture} and click the color.
3. Turn on {u:Show selection} to see what's included. Adjust the ranges and {u:Softness} until it covers only what you want.
4. Turn it off again and use the controls under **Change it**.

To affect only one area, add a [mask](#masks) to the clip and choose it beside {u:Only change}. A clip can have four selections.

To grade one area, such as a face or the sky, set {u:Only change} at the top of {u:Adjust} to a mask.

## Build a grade from several nodes

A node is one complete set of color controls. A normal grade has a single node, and you never have to think about it. With several nodes you can keep steps apart: one balances the shot, one makes the look, one brightens a face.

![The nodes beside the picture](shot:nodes)

Press {u:Nodes} at the top of the color controls, or {k:nodes}, to see them as boxes with lines. The picture runs from {u:Clip} on the left to {u:Result} on the right. Click a node, and all color controls work on it.

| Add | Shortcut | What it does |
| --- | --- | --- |
| {u:Add node after} | {k:nodeAfter} | Works on the result of the chosen node |
| {u:Add node before} | {k:nodeBefore} | Works first, and the chosen node gets its result |
| {u:Add node side by side} | {k:nodeBeside} | Both get the same picture, and their changes are added up. Neither disturbs the other |
| {u:Add layer node} | {k:nodeLayer} | Lies on top of the chosen node. It covers only what it changes |

**Side by side** suits several corrections of one picture, such as one for the sky and one for the skin. **Layers** suit an area that should escape the look below: take the color out of everything, then add a layer that selects the skin and leaves it as it was filmed.

A new layer changes nothing until you use its controls. It then covers the whole picture, unless you set {u:Only change} to a mask or use only {u:Color selections}. Click the box named {u:Layers} to change the order, the {u:Blend mode} and the {u:Strength} of each layer.

**With the mouse**

- Drag from the point on the right of a node to another node to join them.
- Drag a line away from the left of a node to remove it, or drop it on another one.
- Right-click a line and choose {u:Add a node here}.
- Drag a node to move it. {u:Arrange} puts all of them in order again.
- Turn the mouse wheel to zoom, and drag the background to move around. {u:Fit} shows everything.
- Double-click a node to give it a name.
- Right-click a node to turn it off, copy it, or make it the result. {k:nodeOn} also turns it off, which shows quickly what it does.
- Press Delete to remove the chosen node. Click the timeline first if you mean the clip.

{u:Strength} fades a node, and like most settings it can have [keyframes](#motion). The nodes are [a panel](#workspace--arrange-the-panels) that you can move, or give a window of its own.

## Looks and LUTs

- **Looks** on the left are starting points. Clicking one replaces the current grade. Right-click one and choose {u:Add after the current grade} to keep what you have.
- {u:Save current grade} keeps your own for this project. To use it in other projects, save it as a [template](#titles--save-your-own-templates).
- {u:LUT} loads a `.cube` file. Lower {u:LUT strength} if it's too much.

:::note
Many LUTs expect a certain camera's log footage. If the picture turns harsh, that LUT is for converting footage. Load it as the {u:Input LUT} in {u:Interpret footage…} instead.
:::

## Log and HDR footage

Set {u:Camera color} in {u:Interpret footage…} once for each camera. Supported: HLG, PQ, S-Log3, V-Log, Canon Log 3, ARRI LogC3, Apple Log, D-Log and F-Log. Phone HDR is detected automatically.

To deliver HDR, see [Export in HDR](#export--export-in-hdr).

## Copy a grade

Use {u:Copy} and {u:Paste} at the top of the {u:Adjust} panel. Select several clips to paste to all of them.
