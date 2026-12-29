# For developers
Motion Picture Pro is licensed under GPL 3.0 or later. It's an Electron app written in TypeScript and React. Its own WebGL 2 compositor draws the picture, its own mixer makes the sound, and FFmpeg handles files.

## Build it

You need Node.js 22 or newer.

```
npm install
node build/fetch-vendor.mjs   # FFmpeg, speech and vision engines, models
npm start                     # build and run
npm test                      # unit tests and edit fuzzing
npm run test:e2e              # work through the real app
npm run docs                  # rebuild this guide
npm run dist                  # Windows installer, in release/
```

The AI models and the test footage are too big for git. They're in a release of their own on GitHub, and the build downloads them. The scripts that made them are in `build/models/` and `tests/media/`.

Every change is tested on GitHub, including on Windows. When the version number goes up, GitHub builds the installer and prepares the release.

Building the installer on Linux or macOS also works, and needs `7z` and `unzip`.

## Where things are

| Folder | Contents |
| --- | --- |
| `electron/` | App window, file access, FFmpeg jobs, speech and vision processes |
| `src/core/` | Project model, edit operations, commands and shortcuts |
| `src/media/` | Import, decoding, proxies, thumbnails, tracking |
| `src/render/` | Compositor, effects, transitions, titles, playback, previews |
| `src/audio/` | Mixer and audio processors, run in a worker |
| `src/export/` | Presets and the export pipeline |
| `src/ui/` | Interface |
| `docs/` | This guide |
| `build/` | Downloads, installer and docs scripts |
| `tests/` | Unit tests, scripts that drive the real app, and docs screenshots |

## How it fits together

1. The **project** is one plain object in a store. Every change goes through `edit()` or `editSeq()`, which gives it a name for undo and shares unchanged parts between history steps.
2. For each frame, `plan.ts` works out which source frames are needed. `feeder.ts` fetches them, and `compositor.ts` draws them in 16-bit float.
3. Preview and export use the same planner and compositor, so what you see is what you get. Export uses original files in place of proxies, and waits for every frame.
4. FFmpeg, speech and vision run in separate processes, so a crash in one doesn't take the editor down.

Two rules to keep:

- **Time:** positions on a timeline are whole frames. Positions inside a media file are seconds. Keyframe times are frames from the start of the clip.
- **Edits must leave a valid timeline.** The unit tests make 12,000 random edits and check for overlaps, broken links and stranded transitions after each one. If you add an operation, add it there. Use `SEED=42 npm test` to try another sequence.

## Add an effect

Add one entry to `EFFECTS` in `src/render/effects.ts`. Its controls, keyframes, templates and guide entry all follow from it.

```ts
{ type: 'tint', name: 'Tint', cat: 'Color',
  params: [col('c', 'Tint color', '#ff8800'), n('mix', 'Mix', 0, 100, 50, 1, '%')],
  passes: [{ frag: `vec4 s=texture(u_tex,v_uv);
    o=vec4(mix(s.rgb,luma(s.rgb)*u_c,u_mix*.01),s.a);` }] },
```

Each setting arrives in the shader as `u_` plus its key. Color is premultiplied by alpha. Set `pad` if the effect draws outside the clip, and multiply pixel sizes by `u_px` so preview and export match. Transitions work the same way, with `A(uv)`, `B(uv)` and progress `u_p`.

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

If you change the format, keep new fields optional so older projects still open.

## Change this guide

Pages are Markdown files in `docs/pages`, in the order set by `docs/nav.json`. Run `npm run docs` to build them. The app includes the result, and you can host the same folder on any web server.

- `{k:split}` inserts the current shortcut for a command.
- `{u:Export…}` and `{m:File > Record…}` name a button or menu.
- The reference tables come from the source code.

The build stops if a shortcut, button, menu, link or picture doesn't exist, so the guide can't quietly fall out of date. After changing the interface, retake the pictures with `tests/docs/shots.mjs`. The footage in them is drawn by `tests/docs/scene.c`, so it's free to use.

## Release

1. Set the version in `package.json` and update [What's new](#whats-new).
2. Push a tag such as `v1.2.0`.

GitHub Actions builds the installer on Windows and attaches it to a release. The installer isn't signed. To avoid the Windows warning, buy a code signing certificate and sign both the app and the installer.

H.264, H.265 and AAC are covered by patents in some countries. Check whether you need a license before you distribute the app widely or commercially.
