# Edit on the timeline
Video tracks are on top, and higher tracks cover lower ones. Audio tracks are below and are mixed together.

![The timeline with its toolbar](shot:timeline)

## Move around

| Do this | To |
| --- | --- |
| Click or drag the ruler | Move the playhead. Hold Ctrl to snap to cuts, markers and beats |
| {k:back1} {k:fwd1} | Step one frame. Add Shift for ten |
| {k:prevEdit} {k:nextEdit} | Jump to the previous or next cut or marker |
| {k:jklJ} {k:jklK} {k:jklL} | Play backward, stop, play forward. Press J or L again to go faster, up to 8× |
| Ctrl + mouse wheel | Zoom at the pointer |
| Shift + mouse wheel | Scroll sideways |
| Middle-button drag | Pan |
| {k:zfit} | Show the whole sequence |
| Click the timecode at the top left | Type a time. `+24` moves ahead 24 frames |

## Add clips

Drag a clip from the media panel. Where you drop it decides what happens:

- **On an empty space:** it's placed there.
- **On top of other clips:** it replaces what's underneath.
- **Holding Ctrl:** it's inserted, and everything later moves along to make room.

## Select and move

- Click a clip to select it. Picture and sound from the same file are linked, so both are selected.
- **Hold Alt and click** to select only one of them. {k:link} links or unlinks them for good.
- Shift-click to add more clips, or drag a box around them from an empty spot.
- The Select forward tool ({k:trackfwd}) picks everything after the point you click.
- **Hold Alt and drag** to make a copy.
- **Hold Shift while dragging** to turn off snapping for a moment.
- **Escape** cancels a drag before you let go.

## Cut

- {k:split} cuts the selected clips at the playhead. With nothing selected, it cuts the target tracks.
- {k:splitAll} cuts every track.
- The Razor tool ({k:razor}) cuts where you click. Shift-click cuts every track there.

A **target track** is one whose name button is lit. Click the name to turn it on or off. Shortcuts such as {k:trimIn} and pasting use the target tracks.

## Trim

Drag either edge of a clip with the Selection tool. The tip shows how far you've moved and the new length. These variations save time:

| Tool | Shortcut | What it does |
| --- | --- | --- |
| Ripple | {k:ripple}, or Ctrl-drag an edge | Trims, and moves everything after it to close or open the gap |
| Roll | {k:roll} | Moves the cut between two clips. Total length stays the same |
| Slip | {k:slip} | Shows a different part of the clip without moving it |
| Slide | {k:slide} | Moves a clip between its neighbors, which adjust to fit |

{k:trimIn} and {k:trimOut} ripple trim the clip under the playhead without touching the mouse. They're the two most useful editing shortcuts to learn.

## Delete

- {k:delete} removes a clip and leaves a gap.
- {k:rdelete} removes it and closes the gap.
- Right-click a gap for {u:Close gap} and {u:Close all gaps on this track}.
- To remove a stretch across all tracks, set {k:in} and {k:out}, then press {k:extract} to close the gap or {k:lift} to leave it.

## Choose parts of a clip first

This is called three-point editing. It's the quick way to work through long footage.

1. Double-click a clip in the media panel. It opens in the source monitor.
2. Play it. Press {k:in} where the good part starts and {k:out} where it ends.
3. Put the timeline playhead where the clip should go.
4. Press {k:insert} to insert it and push later clips along, or {k:overwrite} to place it over what's there.

{k:match} does the reverse: it opens the clip under the playhead in the source monitor, at the same frame.

## Tracks

Right-click a track's name to add, rename, delete or resize tracks. The buttons beside it hide or mute the track, solo it (audio only), or lock it. Locked tracks can't be changed by accident, and are skipped by commands that cut all tracks.

## Markers

Press {k:marker} to drop a marker. Double-click it to add a name and color. Markers can become YouTube chapters when you export.

## Nest clips

{k:nest} wraps the selected clips into one. Use it to apply a single effect or animation to several clips. Double-click the nested clip to open and edit what's inside.

## Find shots in one long file

For a finished video or a long tape, choose {m:Clip > Find shots…}. Cuts it finds appear in red as you move {u:Sensitivity}. Then split the clip there, or add markers instead.

## Several versions of an edit

One project can hold many sequences. They're listed at the top of the media panel. {m:Sequence > Duplicate sequence} is a safe way to try something. You can also drag one sequence into another.

{m:Edit > History…} lists your last 200 steps, and can jump back to any of them. It starts fresh each time you open the project.
