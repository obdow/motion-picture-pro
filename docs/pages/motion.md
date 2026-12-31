# Motion, keyframes and speed
Move, animate, speed up and steady your clips.

Select a clip and use the {u:Video} tab in the inspector.

## Position and size

| Setting | Notes |
| --- | --- |
| {u:Position X}, {u:Position Y} | Distance from the center, in pixels |
| {u:Scale}, {u:Width}, {u:Height} | 100% is the clip at its fitted size |
| {u:Rotation} | Around the pivot point |
| {u:Tilt X}, {u:Tilt Y} | Turns the clip in 3D, with perspective |
| {u:Fit} | {u:Fill} covers the frame with no bars. {u:Fit} shows the whole picture |
| {u:Motion blur} | Blurs fast keyframed movement so it looks natural |

## Add a movement in one click

Under {u:Movements}, pick a part of the clip and click a card. The small pictures show what each one does.

- {u:At the start}: how the clip comes in, such as {u:Slide from left}, {u:Pop}, {u:Bounce} or {u:Spin}
- {u:All the time}: {u:Slow zoom in}, {u:Pan left}, {u:Pulse}, {u:Shake}, {u:Sway}, {u:Float} and more
- {u:At the end}: how it leaves

{u:Length} sets how long it takes. You can combine a start, an end and one that runs all the time. Movements are ordinary keyframes, so you can change them afterwards.

## Animate with keyframes

A keyframe says "at this moment, this value". The app fills in the movement between them. Nearly every setting can be animated, including effects, masks, volume and color.

1. Put the playhead where the movement starts.
2. Click the diamond beside a setting.
3. Move the playhead, then change the value. A second keyframe is added for you.

Arrows beside the diamond jump between keyframes. To remove them all, right-click the setting's name.

### Keyframes in the timeline

Click the diamond at the left of a track, or press {k:keyRows}, to see a row for every animated setting below its clips.

![Keyframe rows below a clip, and the graph beside the timeline](shot:v2-keyframes)

- Drag a keyframe to move it. Hold Alt while dragging to leave a copy behind.
- Drag across empty space to select several, even from different settings and clips.
- {k:copy} copies them and {k:paste} adds them at the playhead, also in another clip.
- Right-click one for {u:Linear}, {u:Ease}, {u:Ease in}, {u:Ease out} and {u:Hold}. {u:Ease} starts and stops gently. {u:Hold} jumps with no movement.

### Shape the movement

Press {k:graph} for the graph. It shows all animated settings of the clip together. Click names at its left to see only those.

**To add a keyframe,** do one of these:

- Double-click in the graph. On the line, nothing jumps. Above or below it, the setting takes that value.
- Put the playhead where you want it and press {u:Add keyframe}, or click the diamond beside the setting's name.
- For a setting that isn't in the list yet, choose it under {u:Animate a setting}.

A setting needs two keyframes with different values before anything moves.

- Drag a point to change its time or value.
- Drag the yellow handles to control how it speeds up and slows down.
- {u:Value} is where you usually edit. {u:Rate} shows how fast the value changes, which makes a jerk easy to spot.
- Scroll to zoom. {u:Fit} shows everything again.

## Draw a path

1. Select the clip and press {u:Draw path…} under {u:Movements}.
2. Draw its way in the picture. The clip follows at the pace of your hand.

The path stays visible while {u:Move and scale} is on. Drag its points to change it, and the handles to bend it. Click the line to add a point. Right-click for {u:Smooth curve}, {u:Corner}, {u:Smooth whole path} and {u:Straighten path}.

## Speed

Open the {u:Speed} tab, or press {k:speed}. Speeds from 10% to 800% work, and {u:Play backwards} reverses the clip. {u:Keep voices natural} stops speech from sounding high or low.

**Speed ramps** change speed within a clip. {u:Hero}, {u:Bullet}, {u:Montage}, {u:Jump}, {u:Fast start} and {u:Fast finish} are ready-made. {u:Edit speed graph} lets you shape one yourself.

**Freeze frame:** put the playhead on the frame and press {k:freeze}. It holds for two seconds, and you can stretch it.

### Smoother slow motion

Slowing 30 fps footage to 50% shows each frame twice, which looks jerky. From best to quickest:

1. **Shoot at a higher frame rate** and [interpret it](#import--play-60-or-120-fps-footage-in-slow-motion).
2. {u:Create smooth motion} draws new frames in between. It can take minutes for each clip, and fast or complicated movement may show warping. The new frames keep the color depth of your footage.
3. {u:Blend neighboring frames} is instant and slightly blurry.

## Steady a shaky clip

Choose {m:Clip > Stabilize…}. Higher {u:Smoothness} is steadier. {u:Zoom in slightly to hide black edges} crops a little of the picture, and up to a quarter when the camera shook a lot. Without it, the edges show black. It runs in the background, then swaps in the steadied version. Your original isn't changed, and 10-bit, HDR and transparent footage stays what it is.

## Follow something that moves

To pin a label or a clip to something that moves:

1. Select the video clip and open the {u:Masks} tab. Add a rectangle or ellipse.
2. Place it over something flat with clear detail, such as a sign, a screen or the side of a car.
3. Put the playhead where it's clearest and press {u:Track forward}. Use {u:Track backward} for the part before it.
4. Under {u:Make follow}, choose a title or other clip that overlaps this one. It now moves with the object.

If tracking drifts, stop at the frame where it goes wrong, move the mask back into place and track forward again.

To select or hide a person or object that changes shape, use [magic select](#masks--magic-select) instead.
