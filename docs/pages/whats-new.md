# What's new
## Version 2.2

**A second program: Motion Graphics Pro**

- [Make titles, logos and name banners](#graphics) from layers, shapes, text, pictures and video. It looks like the editor, has its own icon, and comes with the same installer
- [Install both apps or only one](#install--install-only-one-of-them). The installer asks, and updates keep your choice
- [Use a graphic in the editor](#graphics-editor) without exporting it. Save a change in Motion Graphics Pro, and the editor shows it
- [Turn clips into a graphic](#graphics-editor--turn-clips-into-a-graphic), and copy clips, layers and keyframes from one program to the other
- [Draw shapes](#graphics-shapes) that stay sharp at any size, draw themselves, repeat, or change into other forms
- [Let layers follow each other](#graphics-layers--let-a-layer-follow-another-one), and show one through another
- [Shortcuts from After Effects](#graphics-shortcuts--coming-from-after-effects), for people who know it

**Also in the editor**

- SVG files can be imported, and stay sharp at any size
- Text that you copied in another program can be pasted into titles

## Version 2.1

**Arrange the window your way**

- [Move every panel](#workspace--arrange-the-panels): drag it by its title to the side of another one, stack several in one place, or close what you don't need
- The inspector, scopes, sound meters, keyframe graph, source monitor and each tab of the media panel are now panels of their own
- Fill the window with one panel by pressing **Shift+Space**
- [Six ready-made layouts](#workspace--save-a-layout), for vertical video, many tracks, small laptops, two screens and more. Save your own, and share them as files
- [Windows on other screens](#workspace--more-than-one-screen) can hold several panels, in one workspace or in all of them
- Narrow panels rearrange what's in them, so the color controls and the meters also fit at the side

**See what your PC is working on**

- [The button for background jobs](#workspace--background-jobs) at the top now opens a list: what runs, how long it still takes, what waits, and what failed. Exports are in it too
- Jobs start in the order you add them, and a waiting one that you cancel is gone at once

**More room for track effects**

- [Effects and ducking of a track](#audio--the-mixer) open in a panel of their own, {u:Sound settings}, instead of squeezing the mixer
- The chosen track is marked in yellow, in the mixer and in the timeline

**Masks that wait for you**

- [A new mask](#masks--what-to-do-with-a-mask) only marks an area. Before, it hid everything around it right away
- The buttons for what a mask does stay lit while they are in use, and a second click stops it

**Hear about new versions**

- [The app looks for a newer version](#install--update) once a day, and shows a button at the top when there is one. It downloads the installer while you keep editing, and starts it when you say so
- You can skip a version, or turn this off in Preferences. [Nothing about you or your projects is sent](#privacy)

## Version 2.0

Version 2 is a new program, written from scratch in Rust. It has the tools of version 1.4, with the same layout and shortcuts, and it opens your projects as they are.

**What's different**

- It's a normal Windows program now. Version 1 carried a whole web browser inside.
- The sound sets the pace of playback. When a section is too heavy, pictures are skipped, and picture and sound stay together.
- Slower and faster clips sound much cleaner. Music stays in tune without wobbling, and no beat is doubled or lost.
- The preview gets smaller by itself while playback struggles, and returns to your chosen quality when you pause.
- The window only redraws when something changes, which leaves more of your PC for the video.
- The installer is about a quarter smaller.
- If something in an AI tool goes wrong, the editor keeps running and tries again on the processor.
- The part that runs the AI tools can report usage to its maker, Microsoft. That's switched off.

**New tools**

- [Movements in one click](#motion--add-a-movement-in-one-click): slide, pop, bounce, shake and many more, for any clip
- [Keyframe rows](#motion--keyframes-in-the-timeline) below the clips, where you can drag, copy and paste keyframes
- A [large graph](#motion--shape-the-movement) that shows several settings together, by value or by rate of change
- [Draw a path](#motion--draw-a-path) in the picture, and the clip follows it
- [Type on the picture](#titles--type-on-the-picture), and give single words their own font, size and color
- 26 more titles and 6 more caption styles, new text animations, accent lines, and a box for every line
- [Captions that move softly](#captions--style-them): color, size and box glide from word to word, and there are two new entrances
- [59 more effects](#effects-list): lens blur, light rays, lens flares, film damage, old TV, oil painting, heat haze, echo, rain, snow, fog and many more
- [Presets, mix, blend mode and handles in the picture](#effects--drag-an-effect-in-the-picture) for effects, new settings for the older ones, and your own presets
- [Steadier stabilizing](#motion--steady-a-shaky-clip) and [cleaner frames in between](#motion--smoother-slow-motion) for slow motion, both with the full color depth of your footage. Clips you processed earlier stay as they were until you do it again.
- [Color nodes](#color--build-a-grade-from-several-nodes): build a grade from steps in a row, side by side or in layers, each with its own mask
- [VST3 plug-ins](#audio--use-your-own-plug-ins) for sound: on clips, tracks and the whole mix, with their own windows
- [OpenFX plug-ins](#effects--use-plug-ins-from-other-makers) for the picture, which work like the built-in effects
- Keyframes for every setting of the sound effects
- [Several screens](#workspace--more-than-one-screen): the video on a whole screen, and panels in windows of their own
- [Large sound meters](#audio--check-your-sound-with-the-large-meters): loudness with a target, true peak, spectrum and stereo, and a check of the whole timeline without playing it
- [More choices for recording](#recording--more-options): any frame rate, a part of the screen, size, quality, format, and levels before you start
- A new logo

**Good to know**

- It takes the place of version 1. Your projects, settings and caches stay.
- Small details look a little different from version 1.
- Finished background cut-outs, erased objects and stabilized clips from version 1 keep working as long as its cache folder exists.

## Version 1.4

**Masks**

- {u:Magic select}: click anything in the picture to select it, then follow it through the clip
- New tools: {u:Pen}, {u:Lasso}, {u:Brush}, {u:Gradient}, {u:Color range} and {u:Brightness}
- Drawn shapes can change over time, grow or shrink, and have round corners
- Limit any effect, grade or color selection to a mask, or to everything outside it
- Masks have names, can be reordered, and can be shown as a tint or in black and white
- {u:Find faces…} blurs or pixelates every face in a clip
- {u:Erase it…} removes an object and fills in the background

**Performance**

- Processor, graphics and memory use in the title bar, and a {u:Performance} panel with graphs
- A test that shows which clip or effect is slowing playback down
- Settings for what the app does by itself when playback struggles or memory runs low

**Other changes**

- This popup appears once after each update. {m:Help > What's new} opens it again.
- The installer is larger, because the new AI models are included and work offline.

## Version 1.3

- Sharper exports. Footage that's resized, such as 4K in a 1080p video, keeps more fine detail.
- New presets: {u:Maximum quality MP4}, {u:ProRes 4444 XQ}, {u:DNxHR 444}, {u:Lossless archive} and {u:PNG images, 16-bit}
- An {u:Effort} setting, and a quality slider that reaches much higher
- 4:2:2 and 4:4:4 color for H.264 and H.265
- Sizes up to 8K, and bitrates up to 800 Mbps
- {u:YouTube 4K} and {u:AV1} are now 10-bit
- 24-bit sound in ProRes and DNxHR files
- Nested sequences use the full detail of the footage inside them
- Footage with 4:4:4 color keeps all of it
- Stabilized and smoothed clips lose less quality. Clips you processed earlier stay as they were until you do it again.

## Version 1.2

- The app is now called **Motion Picture Pro**. It was Reelwright.
- New project files end in `.mppro`. Older `.rwproj` projects still open.
- Setup replaces the older app, and your settings and templates come along.
- This guide is built in. Press {k:help}.
- The app no longer contacts a dictionary server when it starts.

## Version 1.1

- Record your screen, webcam and microphone, each on its own track
- Auto reframe for vertical and square video
- Remove or blur a background without a green screen
- Rendered previews for heavy sections
- Find shots, find the beat, and cut to the beat
- Speaker labels, names in captions, and automatic angle switching
- Templates
- Collect project files, and exchange timelines with Premiere Pro and DaVinci Resolve
- Shot matching, and HDR export in HLG and HDR10
- Fixed: inserting a gap at a cut could leave its transition stranded

## Version 1.0

First release.

## Known limits

- **Windows testing is still early.** Automated tests cover editing, color, sound and export, but they run on Linux. Hardware encoding, graphics-accelerated background removal, PC sound capture and game capture need more testing on real Windows PCs.
- Timeline exchange hasn't been checked inside Premiere Pro or Resolve.
- Graphics and disk use are read from Windows and haven't been tested on many PCs yet. If a graph is missing, everything else still works.
- Erase works best with a steady camera. See [Erase an object](#masks--erase-an-object).
- The preview can't show HDR.
- Plug-ins have been tried with only a few free ones. Video plug-ins use the processor, and their curves and on-screen controls aren't shown.
