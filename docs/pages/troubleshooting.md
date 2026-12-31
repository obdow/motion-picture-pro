# Troubleshooting
Find what you're seeing, and try the fixes in order.

## Starting up

**Windows says it protected your PC.** The installer isn't signed. See [Install](#install--install).

**The app doesn't start, or the picture stays black.** Update your graphics driver from AMD, Intel or NVIDIA, then restart. Over Remote Desktop, graphics may not be available.

**It closed unexpectedly.** Open it again and choose {u:Recover}.

## Importing and playback

**A file won't import.** Check that it plays in another app such as VLC. If it does, the format may be one we [don't support](#formats). If it doesn't, the file may be damaged or only partly copied.

**A clip is red and says the file is missing.** It was moved or renamed, or its drive isn't connected. Use {m:File > Find missing files…}.

**Playback stutters.** See [Smooth playback](#smooth-playback).

**There's no sound.** Look for a muted track (**M**), or a different track set to solo (**S**). Check the volume slider under the picture. New clips are silent for a moment while their sound is prepared.

**Footage looks gray and flat.** It's log footage. Set {u:Camera color} in {u:Interpret footage…}.

**Picture and sound drift apart.** Right-click the clip in the media panel, choose {u:Details…} and look for **variable** beside the frame rate. These clips are supported, so if one drifts, please report it with the file's details.

## Editing

**A shortcut does nothing.** Click the timeline first. While you're typing in a box, single-key shortcuts are off.

**{k:split} cuts the wrong clip.** It cuts what's selected. Press {k:none} to clear the selection, then check which track names are lit.

**A clip won't move or cut.** Its track is locked. Click the padlock beside the track name.

**A transition won't go on.** The two clips have to touch. Zoom in and look for a small gap.

**Everything moved when I deleted something.** That was a ripple delete. {k:undo} puts it back, and {k:delete} leaves the gap.

## Recording

**It stops right after the start, or the picture is black.** See [If something goes wrong](#recording--if-something-goes-wrong).

**It stutters, or you need more than the Record window offers.** See [When to use OBS Studio](#recording--when-to-use-obs-studio).

## Automatic tools

**Captions have wrong words.** Clean up the voice first, then transcribe again. Names and unusual words usually need fixing by hand.

**Beats fall between the real beats.** Right-click the clip and choose {m:Shift beats by half a beat}.

**Auto reframe follows the wrong thing.** Set {u:Follow} to {u:Faces only}. For a single shot, move it by hand.

**Background removal is very slow.** That's normal without a powerful graphics card. Trim the clip first, and use {u:Faster}.

**A cut-out disappeared.** The cache was cleared. Select the clip and remove the background again.

**Cameras didn't sync.** See [If the cameras don't line up](#multicam--if-the-cameras-dont-line-up).

## Exporting

**It fails with a graphics or encoder error.** Set {u:Encoder} to {u:Processor (slow, best quality)} and try again. Then update your graphics driver.

**It fails and mentions the disk or permission.** Choose a folder in your own user account with plenty of free space.

**It's very slow.** Check that {u:Encoder} is on automatic. Grain reduction, smooth motion, large blurs and HDR10 take the longest.

**Colors look different in another player.** Players and browsers vary. Compare in two of them before you change your grade. If the sequence is set to HDR, export with a standard preset for ordinary screens.

**The file is too big.** Lower {u:Quality} by 10, or use {u:Small file}.

## Report a problem

Include:

1. What you did, and what happened instead
2. The exact words of any error
3. The version, from {m:Help > About Motion Picture Pro}
4. Your graphics card and Windows version
5. For a problem file, a screenshot of its {u:Details…}
