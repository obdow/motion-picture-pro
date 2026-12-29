# Export
Turn your edit into a finished file.

Open the {u:Deliver} workspace with {k:wDel}, or press {k:export}.

![Export presets and settings](shot:deliver)

1. Choose a preset.
2. Check the size and length at the bottom.
3. Press {u:Export…} and choose where to save.

Exports wait in the queue on the right and run in the background, so you can keep editing. Later changes don't affect an export that's already in the queue.

## Which preset?

{{presets}}

## Settings worth knowing

**{u:Format}.** H.264 plays everywhere. H.265 is about a third smaller at the same quality but doesn't play in some browsers and older devices. AV1 is smaller again and slower to make.

**{u:Encoder}.** {u:Automatic} uses your graphics chip when it can, which is much faster. {u:Processor (slow, best quality)} makes slightly better files at the same size.

**{u:Effort}.** {u:Best} gets more quality out of the same file size. With {u:Automatic} selected it uses the processor, so it can take several times longer. {u:Fast} is for drafts, and also resizes the picture more simply.

**{u:Quality}.** Around 78 looks the same as the original to most people. Presets start higher, because YouTube and other sites compress your file again. Above 80, files grow quickly. Use {u:Target bitrate} only when someone gives you a number.

**{u:Size}.** You can export larger than your sequence, up to 8K. Enlarging keeps edges crisp but can't add detail that wasn't filmed. If your footage is 4K and your sequence is 1080p, exporting at 2160p uses the full 4K detail.

**{u:Depth}.** 10-bit keeps skies and dark gradients smooth. It's available for H.265 and AV1. If your graphics chip can't make 10-bit files, the processor does it.

**{u:Color detail}.** Leave this on {u:Standard (4:2:0)} for anything people will watch. The higher settings keep sharper color edges for editing and green screen work, but many phones, TVs and browsers can't play them.

**{u:Loudness}.** Sets the whole mix to a standard level. Use −14 for YouTube and −16 for podcasts.

**{u:Only between in and out}.** Exports just the part you've marked with {k:in} and {k:out}.

## Get the best quality

| You're making | Use |
|---|---|
| A YouTube video | {u:YouTube 4K}, even for a 1080p project. YouTube usually gives larger uploads a better quality version. |
| A finished video for a client to watch | {u:Maximum quality MP4} |
| A file someone will edit or grade | {u:ProRes 422 HQ}, or {u:DNxHR HQX} for Avid |
| Graphics with transparency | {u:ProRes 4444} |
| A master to keep | {u:Lossless archive}. Check that your other apps open MKV files with FFV1 before you rely on it. |
| Frames for compositing | {u:PNG images, 16-bit} |

An export can't look better than its source. Start with the best original you have, and avoid exporting a file that has already been exported.

:::note
{u:Lossless archive} stores the finished picture in 10-bit color with nothing lost to compression. {u:PNG images, 16-bit} files hold about 12 bits of real precision. Clips you've stabilized or given smooth slow motion are processed in 8-bit.
:::

## Export in HDR

HDR keeps brighter highlights and stronger colors on screens that can show them. It only makes sense when your footage is HDR or log.

1. In {m:Sequence > Sequence settings…}, set {u:Color} to {u:HDR}. Do this before you grade, because grades and LUTs made for standard color will look different.
2. Edit as usual. The preview shows a standard version.
3. In {u:Deliver}, two more presets appear:
   - {u:HDR (HLG)} for YouTube and phones
   - {u:HDR10} for TVs. It uses the processor, so it's slower.

You can also export a standard version from the same sequence with any other preset.

:::note
Since the preview can't show HDR, check the file on an HDR screen before you publish it.
:::

## Save a single frame

For a thumbnail, put the playhead on the frame and press the camera button under the picture. It saves a full-size PNG or JPEG.
