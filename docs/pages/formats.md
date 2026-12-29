# Files and formats
What the app can open and what it can make.

## What you can import

| Kind | Files |
| --- | --- |
| Video | {{ext:video}} |
| Sound | {{ext:audio}} |
| Images | {{ext:image}} |
| Captions | SRT and VTT, from the {u:Captions} workspace |
| Color | `.cube` LUTs, 1D and 3D |
| Timelines | Final Cut Pro 7 XML, from Premiere Pro or Resolve |

Decoding is done by FFmpeg, so most codecs inside these files work, including H.264, H.265, AV1, VP9, ProRes, DNxHR and 10-bit footage. Clips with a changing frame rate, such as phone and screen recordings, are supported. Images last five seconds when you add them, and can be stretched.

**Not supported:** camera RAW (such as BRAW, R3D and CR3), files with copy protection, and Dolby Vision's extra layer. Dolby Vision clips from iPhones play as HLG.

## What you can export

{{presets}}

Any size from 16 × 16 up works for a sequence, and presets go to 2160p. Frame rates: {{fps}}.

## Color formats

| Setting | For |
| --- | --- |
| Automatic | Phone HDR, and anything correctly tagged |
{{transforms}}
