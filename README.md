# Motion Picture Pro

A free, open source video editor for Windows 10 and 11 (64-bit), with a second program for motion graphics. Website, with the download and the guide: https://obdow.github.io/motion-picture-pro/

## What it does

**Record.** Screen, window or game with PC sound, webcam and microphone, each saved to its own file and placed on its own track.

**Edit.** Multi-track timeline with ripple, roll, slip and slide trimming, linked picture and sound, three-point editing from a source monitor, markers, nested sequences, and multicam synced by sound. Find shots, cut to the beat, switch angles by speaker, and save templates for reuse. Timelines go to and from Premiere Pro and DaVinci Resolve as Final Cut Pro 7 XML.

**Motion.** Keyframes in the timeline and in an editable graph, ready-made movements, paths drawn on the picture, speed ramps, motion tracking, stabilization, motion blur, animated titles that you type on the picture, background removal without a green screen, auto reframe for vertical video, 92 effects with presets, blend modes and handles in the picture, and 20 transitions.

**Motion Graphics Pro.** A program of its own for titles, logos and name banners: layers, shapes, paths that change their form, layers that follow each other, nested compositions, and SVG import. Graphics appear in the editor without exporting, and update there when they are saved.

**Masks.** Magic select that finds and follows anything you click, pen, lasso, brush, gradient, color and brightness masks, masks on single effects and grades, face blurring, and object erase.

**Window.** Move, stack or close every panel, spread them over several screens, and save layouts. Six are included, for example for vertical video.

**Performance.** Live readout of processor, graphics and memory, a test that finds what slows playback down, and automatic preview quality.

**Color.** Wheels, curves, hue curves, color selections, LUTs, scopes, shot matching, and conversion for HLG, PQ, S-Log3, V-Log, Canon Log 3, LogC3, Apple Log, D-Log and F-Log.

**Sound.** Mixer with EQ, compressor, de-esser, gate, noise reduction, reverb and limiter; ducking; voice isolation; loudness metering.

**Captions.** Offline transcription with speaker names, animated captions, SRT and VTT, and editing by deleting words from the transcript.

**Deliver.** H.264, H.265, AV1, ProRes up to 4444 XQ, DNxHR up to 444, lossless FFV1, VP9, GIF, 8 and 16-bit PNG, WAV and MP3, at sizes up to 8K, with 10-bit and 4:4:4 color, using NVIDIA, AMD or Intel encoders when present. HDR export as HLG or HDR10. Exports run in the background, and heavy sections can be rendered ahead for smooth playback.

## Documentation

Press F1 in the app. The source is in `docs/`: guides for common kinds of video, a full manual, a visual list of every effect, shortcuts, troubleshooting, and notes for developers.

## Build it

The app is written in Rust, in the folder `native/`. The Windows version is built on Linux, for example in WSL. You need Rust and Node.js 22. `bash build/setup-linux.sh` installs the rest.

```
npm ci
. native/env.sh linux          # fetch FFmpeg and point the build at it
cd native && cargo test        # unit tests and edit fuzzing
bash package.sh                # Windows app and installer, in native/dist
```

GitHub builds every change and tries it on Windows. Raising the version in `native/Cargo.toml` prepares a draft release with the installer.

How the code is organized and the project file format are in the guide under For developers (`docs/pages/developers.md`).

## Status

Version 2 is the current version. It opens projects from version 1, including those from when the app was called Reelwright.

Automated tests cover editing, color, sound and export on Linux, and the main features plus the installer on Windows. Playback speed, hardware encoding, AI on graphics cards, PC sound capture and game capture still need testing on real PCs.

## License

GPL-3.0-or-later. See `LICENSE` and `THIRD-PARTY.md`.
