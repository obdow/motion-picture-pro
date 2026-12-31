# Masks and magic select
Pick out part of the picture, then cut it out, hide it, or change only that part.

![Magic select on a clip](shot:magic)

Select a clip and open the {u:Masks} tab. A new mask only marks an area with a tint. The picture stays as it is until you choose [what to do with it](#masks--what-to-do-with-a-mask).

| You want to | Use |
| --- | --- |
| Select a person, pet, car or product | [Magic select](#masks--magic-select) |
| Hide every face in a clip | [Find faces](#masks--hide-faces) |
| Take something out of the shot | [Erase](#masks--erase-an-object) |
| Change the sky or one color | {u:Color range}, {u:Gradient} or magic select |
| Cover a fixed area | {u:Rectangle}, {u:Ellipse}, {u:Pen}, {u:Lasso} or {u:Brush} |

## Magic select

1. Press {u:Magic select} and click the thing you want.
2. If it took too little or too much, choose {u:Part}, {u:Object} or {u:Whole}.
3. Click anything that's missing. Alt+click anything that shouldn't be there.
4. Press {u:Follow through clip}.

For something hard to click, choose {u:Drawing a box} and drag a box around it.

**Fast or Best?** {u:Fast} is right for most clips. {u:Best} takes about three times longer and gives finer edges. Both run in the background and can take several times the clip's length, so trim the clip first.

**If it goes wrong partway,** stop on that frame, click to correct it, and press {u:Follow again}. Each corrected frame guides the frames around it.

{u:Snap to edges} pulls the selection onto the edges in the picture. Lower it if the edge flickers.

:::tip
Magic select also works on photos. There's nothing to follow, so one click is enough.
:::

## What to do with a mask

Press a button under {u:Use it to}. It stays lit while it's in use:

- {u:Cut it out} keeps only what's selected. Put another clip on the track below to fill the space.
- {u:Hide it} removes what's selected.
- {u:Blur it} and {u:Pixelate it} cover it.
- {u:Change its color} opens the color controls for that area only.
- {u:Blur the rest} and {u:Change the rest} do the opposite.
- {u:Erase it…} fills in what was behind it.

Click a lit button again to stop. The color buttons open the color controls instead, so that your settings aren't lost. One mask can do several things at once, such as blur an area and change its color.

**Any other effect** can be limited too. Add it, then set {u:Only change} to a mask in the Effects tab. Turn on {u:Outside} to affect everything else. The Color workspace has the same setting for the whole grade and for each color selection.

**On an adjustment layer,** a new mask limits the whole layer right away. Click {u:Limit the whole layer} to change that.

## Draw a mask

![An ellipse mask on a clip](shot:mask)

- {u:Rectangle} and {u:Ellipse}: drag to place, drag the corners to resize. {u:Round corners} softens a rectangle.
- {u:Pen}: click to place points, or drag to make a curve. Click the first point to finish. Backspace removes the last point.
- {u:Lasso}: draw around something in one stroke.
- {u:Brush}: paint the area. Hold Alt to erase, and press [ and ] to change the size.
- {u:Gradient}: fades from one side to the other. Drag the middle to move it, and the end to turn it or change its length.

To edit a drawn shape, drag its points and handles. Double-click an edge to add a point, and Alt-click a point to remove it.

**Change a shape over time.** Turn on {u:Change the shape over time}, move the playhead and drag the points. The shape moves smoothly between the versions you make.

**Follow a sign or screen.** Drawn shapes can [follow movement](#motion--follow-something-that-moves).

## Mask a color or brightness

1. Press {u:Color range} or {u:Brightness} and click the picture.
2. Shift+click other shades to add them.
3. Adjust the ranges and {u:Softness} until only the right area is covered.

## Combine masks

Masks work from the top of the list down. {u:Combine} sets what each one does to those before it: {u:Add}, {u:Subtract} or {u:Intersect}. Drag to reorder them, and double-click a name to change it.

For example, select a person with magic select, then {u:Subtract} a brush mask to leave out something they're holding.

{u:Show mask} shows what's covered, as a tint or in black and white. It's only for you and never appears in an export.

## Hide faces

1. Press {u:Find faces…} and choose {u:Blur them} or {u:Pixelate them}.
2. Play the clip through.
3. Fix anything that was missed. Each face has its own mask that you can move, or add another with {u:Ellipse} and press {u:Blur it} or {u:Pixelate it}.

:::warn
Faces that are turned away, small, blurred or partly covered can be missed. If someone must not be recognized, check every moment of the exported video before you share it. Remember that clothes, voices and places can identify people too.
:::

For number plates, screens and logos, use magic select and {u:Pixelate it}.

## Erase an object

1. Select the object with magic select and follow it through the clip.
2. Give its shadow, reflection and anything it carries their own masks. Otherwise they stay behind.
3. Press {u:Erase it…} and tick everything that should go.

The space is filled with the real background from other moments in the clip. What the camera never saw is painted in by AI.

It works best when the camera is steady and the object moves across a still background. It struggles when the camera moves past close objects, when other people cross behind, or when the object fills much of the frame. Check the result at full size.

Your original file isn't changed. Switch {u:Erased object} off to compare, or delete it to bring the object back.
