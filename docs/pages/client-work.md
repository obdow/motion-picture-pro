# Film and client projects
For bigger jobs: heavy footage, several people, and files other apps have to open.

## Start right

- **Copy the camera cards first**, then import from the copy. Keep all of a project's footage in one folder.
- **Set the sequence deliberately.** Choose {m:Sequence > New sequence…} and set the size and frame rate you'll deliver.
- **Make folders** in the media panel for each day, scene or camera.

## Edit heavy footage smoothly

10-bit, ProRes and footage taller than 1440 pixels automatically get [proxies](#smooth-playback): light 720p stand-ins used only while editing. Export always uses the originals.

## Choose shots with three-point editing

This is faster than dragging whole clips and trimming them. See [Choose parts of a clip first](#timeline--choose-parts-of-a-clip-first).

## Work with Premiere Pro or DaVinci Resolve

{m:File > Export timeline for Premiere or Resolve…} saves a Final Cut Pro 7 XML file that both apps read. {m:File > Import timeline from Premiere or Resolve…} brings one in.

| Carried over | Left behind |
| --- | --- |
| Cuts and clip positions | Effects and color grades |
| Position, scale, rotation and opacity | Titles, shapes and captions (export captions as SRT) |
| Constant speed changes | Masks and cut-outs |
| Clip volume | Audio effects and ducking |
| Dissolves. Other transitions become dissolves | Speed ramps, which become one average speed |

After an export, the app lists what it left out. A good order is to cut here, send the XML and footage to the colorist, and bring their graded file back.

:::note
This has been tested by sending timelines out and reading them back in. It hasn't yet been checked inside Premiere Pro or Resolve, so test a short timeline before you rely on it.
:::

## Deliver

| They ask for | Use |
| --- | --- |
| A review copy | {u:Small file} |
| A master | {u:ProRes 422 HQ} or {u:DNxHR HQ} |
| Graphics with transparency | {u:ProRes 4444} or {u:PNG images} |
| HDR | [Export in HDR](#export--export-in-hdr) |
| Broadcast loudness | Set {u:Loudness} to −23 LUFS (Europe) or −24 LUFS (US) |
| Captions as a file | Turn on {u:Also save an SRT file} |

## Archive

When the job is done, choose {m:File > Collect project files…}. It copies the project and its footage into one folder you can move to another drive or PC.
