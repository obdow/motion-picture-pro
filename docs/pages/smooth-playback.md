# Smooth playback
What to do when the preview can't keep up.

Exports aren't affected by any of this. They always use every frame at full quality.

## Find the cause

![The performance panel, with example numbers](shot:perf)

1. Move the playhead to where it stutters.
2. Choose {m:View > Performance…}, or click the numbers in the title bar.
3. Press {u:Test this frame}.

The app tests each clip and effect, shows which ones take the most time, and offers a fix. The number beside each one is how long it takes for one frame. At 30 fps, everything together has to fit in 33 ms.

The graphs show the last two minutes. Blue is the whole computer and yellow is this app. {u:This computer} lists your hardware and which formats your graphics chip can export.

## What the app does by itself

These are in the panel's {u:Settings} tab and in {m:File > Preferences…}:

- {u:Lower preview quality when playback falls behind} is on. The picture returns to your chosen quality when you pause.
- {u:Pause AI work while playing} is on. Following, erasing and background removal wait until you stop.
- {u:Make proxies when footage is too heavy to play} is off, because proxies use disk space.
- {u:Render heavy sections when idle} is off.
- {u:Clear saved pictures when memory runs low} is on.
- {u:Tell me when playback struggles} shows a link under the picture.

If it still stutters, try these in order.

## 1. Lower the preview quality

Set the menu above the picture to {u:Half} or {u:Quarter}. This helps most with 4K and with several effects.

## 2. Let proxies finish

A proxy is a light 720p copy used only for editing. The app makes one by itself when a clip is:

- taller than 1440 pixels
- HDR or 10-bit
- in a format your graphics chip can't play directly, such as ProRes

Clips with a finished proxy show **Proxy** on their picture. To make one for any other clip, right-click it and choose {u:Make proxy}. {m:View > Use proxies} switches between proxies and originals.

## 3. Render the heavy parts

Look at the thin line at the bottom of the ruler. **Red** means that part is hard to play. Press {k:renderPv} and it turns **green**: it now plays from a finished file.

- With in and out points set, {k:renderPv} renders only that range.
- {m:Sequence > Render whole timeline} does everything.
- {m:View > Render previews when idle} does it by itself whenever you pause for a moment.

Changing a section makes its preview out of date, and only that section needs rendering again. Undoing the change brings it back. Preview files are 720p and aren't used for export.

## 4. Check the computer

- **Update the graphics driver.** On laptops, this makes a real difference.
- **Plug in.** Laptops slow down on battery.
- **Use a fast drive.** Keep footage on an SSD rather than a USB stick or network drive.
- **Move the cache.** In {m:File > Preferences…}, {u:Move cache…} puts it on a faster or emptier drive.

## The media cache

The cache holds prepared sound, waveforms, proxies, previews and cut-outs. {u:Clear cache} in Preferences frees the space.

:::warn
Clearing it deletes finished cut-outs and stabilized or smoothed clips too. Projects that use them will need those steps again. {m:File > Collect project files…} keeps copies of them with the project.
:::
