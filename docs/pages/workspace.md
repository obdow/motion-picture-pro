# Tour of the window
The window rearranges itself for the job you're doing. Five workspaces sit at the top right.

| Workspace | Use it to | Shortcut |
| --- | --- | --- |
| {u:Edit} | Cut, arrange, add titles and effects | {k:wEdit} |
| {u:Color} | Correct and grade the picture | {k:wColor} |
| {u:Audio} | Mix tracks and clean up voices | {k:wAudio} |
| {u:Captions} | Transcribe, edit by text, style captions | {k:wCap} |
| {u:Deliver} | Export | {k:wDel} |

Each workspace remembers its own arrangement of panels.

## The Edit workspace

![The Edit workspace](shot:edit)

- **Left:** your clips, plus the {u:Effects}, {u:Transitions}, {u:Titles} and {u:Templates} tabs.
- **Middle:** the program monitor shows what the timeline looks like at the playhead. When you double-click a clip in the media panel, a source monitor opens beside it.
- **Right:** the inspector, with every setting for the selected clip.
- **Bottom:** the toolbar and timeline.

Drag the thin bars between panels to resize them. You can also [put every panel somewhere else](#workspace--arrange-the-panels).

## The program monitor

Click a clip in the picture to select it, then:

- **Move:** drag it. It snaps to the center; hold Ctrl to stop that, or Shift to move in a straight line.
- **Resize:** drag a corner. Drag a side to stretch it.
- **Rotate:** drag the round handle. Hold Shift for 15° steps.

The menu above the picture switches those handles between {u:Move and scale}, {u:Crop} and {u:Masks}. The one beside it sets preview quality. {u:Half} is a good everyday choice and doesn't affect your export.

The buttons below the picture, from left to right after the volume slider, loop playback, show the clip without its effects, show safe margins, and save the current frame as an image.

## Arrange the panels

![A layout for vertical video, with the Transitions panel on its way to a new place](shot:layout)

Every panel can go where you want it. Take it by its title. Panels without a title, such as the timeline and the mixer, have a line of small dots at the top instead.

| Do this | To |
| --- | --- |
| Drag it to the side of another panel | Put it there. The yellow area shows how much room it gets |
| Drag it to the middle of another panel, or onto its title | Stack them. They share the space, and you switch with their titles |
| Drag it to the edge of the window | Give it the whole height or width |
| Drag the empty part of a title | Move everything that's stacked there |
| Press Esc while dragging | Leave everything as it was |

**Without dragging:** right-click a title, or click the three dots beside it. The menu can move a panel, stack it, close it, or add another one there.

**Fill the window:** point at a panel and press {k:fill}, or double-click its title. Press the keys again to see the others.

**Open and close:** {m:Window > Panels} lists all panels, and most work in every workspace. A closed panel comes back to its old place.

| Panel | Shows |
| --- | --- |
| {u:Multicam angles} | All cameras of a multicam clip |
| {u:Keyframe graph} | Keyframes as curves |
| {u:Sound level} | The level of everything you hear. Make it wider to see numbers |
| {u:Loudness meters} | Loudness, spectrum and stereo width |
| {u:Sound settings} | Volume, voice tools and effects of the selected clip, or effects and ducking of a track |
| {u:Scopes} | The colors of the picture as graphs |

## Save a layout

{m:Window > Layouts} switches all workspaces at once:

| Layout | Good for |
| --- | --- |
| {u:Standard} | Most work |
| {u:Tall timeline} | Projects with many tracks |
| {u:Vertical video} | Shorts, Reels and TikTok. The picture gets a tall column |
| {u:Large picture} | Judging the picture while you work |
| {u:Small laptop screen} | Little space. Panels are stacked |
| {u:Two screens} | The picture on your second screen, everything else on the first |

- **Your own:** arrange everything, then choose {m:Window > Save layout as…}. After more changes, {m:Window > Save changes to the layout} updates it.
- **Only one workspace:** {m:Window > Layout for this workspace only} leaves the other four alone.
- **Start again:** {m:Window > Reset this workspace} returns to the layout you chose. {m:Window > Back to the arrangement before} undoes your last choice.
- **On another PC:** {m:Window > Save layout as a file…} and {m:Window > Open a layout file…} carry it over.

## More than one screen

With a second screen, you can give your panels more room, or see the video large while you edit. The {u:Window} menu has both.

![The layout Two screens: the picture on one screen, everything else on the other](shot:windows)

**The video on a whole screen**

Press {k:video}. The video fills your other screen, without buttons or handles, and follows everything you do. Press {k:video} again to end it, or Esc on the screen with the video.

- With more than two screens, choose one under {u:Screen for the video}.
- With one screen, the video covers the app. That's a quick way to watch your edit in full size.
- A large screen needs a larger preview, which is more work for your PC. If playback gets rough, lower the preview quality above the picture.

**Panels in their own windows**

Drag a panel by its title out of the window and let go. Or choose it under {m:Window > In a window of its own}. The other panels fill the space it leaves.

- A window can hold several panels. Drag more of them into it, and arrange them as in the main window.
- To bring panels back, close their window, or drag them back. {m:Window > Put all panels back} returns all of them.
- A window belongs to the workspace where you opened it. To see it in all five, open the panel's menu and choose {u:Keep this window in every workspace}.
- You can drag clips, effects and titles from one window to another, and shortcuts work in every window.
- Dialogs always open in the main window.

The app remembers your windows for the next time. If a screen is missing or gets unplugged, its windows move to a screen that's there. The full-screen video comes back when you plug the screen in again.

## Changing values

Every number in the app works the same way.

| Do this | To |
| --- | --- |
| Drag a number sideways | Change it. Hold Shift to go faster, Ctrl to go slower |
| Click it | Type a value. Simple sums work, such as `1920/2` |
| Double-click a slider | Reset it |
| Right-click its name | Reset it, or see its keyframes |

## Background jobs

Long jobs such as exports, transcribing, making proxies or removing a background run while you edit. A small button at the top right shows what's running, how far it is, and how many more there are. Click it for the details:

![The list of jobs, with an export running and others waiting](shot:jobs)

- **Running now:** progress, the time left, how long it has been running, and what the job does. The time left appears after a few seconds, when it can be estimated.
- **Waiting:** the jobs that start next, in this order. Up to three light jobs run at once, but only one heavy job, such as AI or stabilizing. Exports have a line of their own, so one can run beside these.
- **Failed:** what went wrong. {u:Clear} empties this part.

Press the cross beside a job to cancel it, or {u:Cancel waiting jobs} to cancel all that haven't started. Exports, AI jobs and previews pause while you play the video, and carry on afterwards.
