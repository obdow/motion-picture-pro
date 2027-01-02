# For developers
Motion Picture Pro is licensed under GPL 3.0 or later. Version 2 is written in Rust, in the folder `native/`. It draws with wgpu, which uses DirectX 12 on Windows, has its own compositor and sound mixer, and handles files with FFmpeg's libraries. The interface uses egui.

## Build it

The Windows version is built on Linux, for example in WSL. You need Rust, `gcc-mingw-w64-x86-64`, `libclang-dev`, `nsis` and Node.js 22 for this guide.

```
npm ci
. native/env.sh linux            # fetch FFmpeg and point the build at it
cd native && cargo test          # unit tests and edit fuzzing
cargo run --bin motion-picture-pro -- some-video.mp4    # the app itself also runs on Linux, for testing
cargo run --bin motion-graphics-pro
bash package.sh                  # Windows app and installer, in native/dist
```

The compiler version is fixed in `rust-toolchain.toml`. Some versions make Windows programs that crash at the start, and `check-exe.py` looks for that.

The program tests itself with `--selftest`, `--formats`, `--ai`, `--record`, `--probe` and `--measure`. `src/lib.rs` describes them. Every change is tried on real Windows by GitHub. When the version in `Cargo.toml` goes up, GitHub also prepares a draft release.

## Where things are

| Files in `native/src/` | Contents |
| --- | --- |
| `model.rs`, `time.rs`, `ops.rs`, `doc.rs` | Project, edit operations, undo |
| `media.rs`, `feed.rs`, `derive.rs`, `library.rs` | Import, decoding, proxies |
| `motion.rs` | Steady footage, and frames in between for slow motion |
| `suite.rs`, `main.rs`, `graphics.rs` | The two programs. They share everything else |
| `graphic.rs`, `vector.rs`, `svg.rs` | Layers, compositions, shapes, and reading SVG files |
| `link.rs` | Graphics in the editor: reading them, noticing changes, and the clipboard that both programs share |
| `plan.rs`, `compose.rs`, `paint.rs`, `looks.rs`, `shaders.wgsl` | What each frame shows, and drawing it |
| `nodes.rs` | How the nodes of a grade are joined |
| `player.rs`, `mixer.rs`, `dsp.rs`, `levels.rs` | Playback, sound and its meters |
| `plugs.rs`, `plughost.rs`, `vst.rs` | Sound plug-ins: the editor's side, the process that runs them, and VST3 itself |
| `films.rs`, `filmhost.rs`, `ofx.rs` | Video plug-ins, in the same three parts. `ofx.rs` is OpenFX itself |
| `export.rs`, `settings.rs` | Export |
| `ai.rs`, `vision.rs`, `erase.rs`, `speech.rs` | AI tools, run in processes of their own |
| `smart.rs`, `masks.rs`, `captions.rs`, `hear.rs`, `record.rs`, `share.rs`, `xmeml.rs` | The larger tools |
| `app.rs`, `cmd.rs`, `work.rs` | The app, commands and background jobs |
| `update.rs` | Looking for newer versions, and fetching the installer |
| `ui/` | Interface |
| `ui/layers.rs`, `ui/draw.rs` | The list of layers, and drawing in the picture |
| `ui/desk.rs`, `ui/dock.rs`, `ui/windows.rs` | Where each panel is, drawing and dragging them, and the other windows |
| `anim.rs`, `rich.rs` | Keyframes and movements, and titles whose letters have their own style |
| `assets/effects.json` | The effects added in version 2 |
| `assets/looks.json` | The older effects, transitions, sound effects, looks and titles |
| `assets/titles.json` | More titles and caption styles |

## How it fits together

1. The **project** is shared between the window, the player and undo without copying. An edit copies only the parts it changes. Every edit goes through `doc.edit()` with a name for undo.
2. For each frame, `plan.rs` works out which source frames are needed. `feed.rs` fetches them, and `compose.rs` draws them in 16-bit float.
3. Preview and export use the same planner and compositor, so what you see is what you get. Export uses original files in place of proxies, and waits for every frame.
4. **Sound is the clock.** The picture follows it, and skips frames that come too late.

Two rules to keep:

- **Time:** positions on a timeline are whole frames. Positions inside a media file are seconds. Keyframe times are frames from the start of the clip.
- **Edits must leave a valid timeline.** The unit tests make 60,000 random edits and check for overlaps, broken links and stranded transitions after each one. If you add an operation, add it there.

## Project files

An `.mppro` file is JSON.

| Field | Contents |
| --- | --- |
| `app`, `version` | `motion-picture-pro` and `1`. Files from before 1.2 say `reelwright` |
| `media` | Every clip: path, size, frame rate, color, transcript, beats, speakers |
| `sequences`, `seqOrder`, `active` | The timelines, their order, and the open one |
| `sequences.*.tracks[].clips[]` | `start` and `dur` in frames, `srcIn` in seconds, plus `tf`, `effects`, `grade`, `masks`, `audio` |
| `luts`, `colorPresets` | LUTs and saved looks |

A value that can be animated is either a number or `{ "k": [{ "t": 0, "v": 100, "e": "ease" }] }`.

A graphic (`.mgpro`) has the same format, and `motion-graphics-pro` as its `app`. Its sequences have `graphic: true` and a fixed `length`, each layer has a track of its own, and clips can have `vector`, `parent` and `window`.

If you change the format, keep new fields optional so older projects still open.

## Change this guide

Pages are Markdown files in `docs/pages`, in the order set by `docs/nav.json`. Run `npm run docs` to build them into `native/dist/guide`. `npm run site` builds the website from `site/`, with the same guide inside.

- `{k:split}` inserts the current shortcut for a command.
- `{u:Export…}` and `{m:File > Record…}` name a button or menu.
- The reference tables come from the source code.

The build stops if a shortcut, button, menu, link or picture doesn't exist, so the guide can't quietly fall out of date.

H.264, H.265 and AAC are covered by patents in some countries. Check whether you need a license before you distribute the app widely or commercially.
