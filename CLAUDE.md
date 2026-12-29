# Motion Picture Pro

Free, open source (GPL-3.0-or-later) video editor for Windows 10 and 11. Electron, TypeScript, React. The person who owns this project is not necessarily a programmer: explain results in plain words, say what changed in the app, and say what was not tested.

`docs/pages/developers.md` explains the architecture, how to add an effect, and the project format. Read it before larger changes. `docs/pages/` is also the manual, so it tells you what every feature is supposed to do.

## Commands

| | |
| --- | --- |
| `bash build/setup-linux.sh` | Prepares a fresh Linux machine. Cloud sessions run it on start; the log is `/tmp/setup.log` |
| `npm test` | Unit tests, including 12,000 random edits. Seconds. Run after every change |
| `npm run build` | Types, guide check, app into `dist/` and `dist-electron/`. Needed before any app test |
| `npm run test:e2e -- masks export` | Drives the real app. Name the suites that touch your change |
| `npm run test:e2e` | All everyday suites, about 45 minutes on 2 cores. Run it in the background |
| `npm run format` | Prettier. GitHub refuses unformatted code |
| `npm run docs` | Rebuilds the guide and reports labels, links or pictures that no longer match the app |

Suites are in `tests/e2e/`. Output goes to `.test/logs`, screenshots to `.test/shots`. Look at the screenshots after changing the interface. `masks:magic` passes an argument to a suite. `beat`, `quality`, `look`, `screens`, `soak` and `rawstart` print measurements for a person to judge.

## Rules that keep it working

- **To end the app in a test, use `app.crash()` or `app.close2()`** from the harness. On Windows `app.process()` is only the `cmd.exe` that started the app, and killing it leaves the app running.
- **One app test at a time.** Two copies of the app on a small machine make each other time out. Start it with `launch()` from the harness: Playwright hangs if it attaches while the window is being made, so the app waits with its window until the test is ready (`RW_HOLD`).
- **Edits go through `edit()` or `editSeq()`** with a name for undo. Timeline positions are whole frames, media positions are seconds, keyframes count from the start of the clip.
- **Never return a new array or object from a store selector** (`useStore(s => s.jobs.filter(...))`). React loops and crashes. Select first, then filter.
- **New messages between the window and the main process** must be added to the lists `CH` and `EV` in `electron/preload.ts`, or they are silently blocked.
- **Preview and export share one compositor.** Anything visual must look the same in both, so check both.
- **Interface text and the guide are checked against each other.** If you rename a button, update `docs/pages/*.md` until `npm run docs` is quiet. New features need a section in the guide.
- **Interface wording:** plain verbs, sentence case, no jargon, no exclamation marks. An error says what happened and what to do next.
- **Old projects must open.** New fields in `src/core/types.ts` need a default when they are missing. The `upgrade` suite opens a real project from version 1.1.
- **AI runs on DirectML and falls back to the processor.** `electron/vision.ts` compares a test result from the graphics card before trusting it. Keep that check: some drivers return wrong numbers without an error.
- **The owner's PC has an integrated AMD GPU.** Preview speed and graphics memory matter more than on a gaming PC.
- Don't commit anything from `vendor/`, `.test/` or `release/`.

## Big files

AI models and test footage are not in git. They are in the GitHub release named in `build/assets.json`, made by `.github/workflows/assets.yml`, and downloaded by `node build/get-assets.mjs`. After changing `build/models/` or `tests/media/`, raise the number in `build/assets.json`; the next build makes the new files. `tests/media/make.py` makes the footage locally in about 10 minutes.

Check the license of any new model or library before using it: it must allow use in a GPL app and commercial use of the results. Add it to `THIRD-PARTY.md`.

## Windows

The app is for Windows, but this machine is Linux. The Build workflow on GitHub starts the packaged app on real Windows (`tests/e2e/smoke.mjs`), then installs and uninstalls it. Those machines have no graphics card, so these remain untested unless the owner reports on them: AMD, NVIDIA and Intel encoding, DirectML speed, and screen and game capture with PC sound. The GPU and disk graphs do return numbers there, but have never been checked on a real graphics card. Say so when a change touches them. Never claim something works on Windows from a Linux test.

To try something on Windows without the whole build, push a branch named `try-windows-...`. The suites come from a line in the last commit message, for example `suites: smoke masks:magic`. It takes 10 to 40 minutes. The first real run on Windows was on 2026-12-28 with 1.4.0: `smoke`, `session`, `guide`, `masks:magic`, `advanced`, `upgrade` and installing and uninstalling pass. Add a line `installer: yes` to test the installer too.

GitHub's machines draw in software, up to 20 times slower than a cloud session. Run the heavy suites (`render`, `export`, `vision`, `masks`, `perf`, `formats`) in your own session before merging changes to graphics or export. GitHub runs only the lighter ones on Linux. The repository is private, so build minutes are limited, and Windows minutes count double: batch changes instead of pushing each one.

Read results with `gh run list` and `gh run view <id> --log-failed`. If GitHub's GraphQL is refused, use `gh api repos/{owner}/{repo}/actions/runs`. The tests print everything into the job log, because attached files may be blocked from a cloud session.

## Releasing

1. Raise `version` in `package.json` and `package-lock.json` (`npm version 1.5.0 --no-git-tag-version`).
2. Add an entry at the top of `src/ui/news.ts`. The app shows it once after the update. Write it for people who edit videos.
3. Update the guide and `README.md`, and add pictures if a feature is new (`tests/docs/shots.mjs`).
4. Merge to `main`. GitHub builds the installer and prepares a **draft** release. The owner publishes it.

Cloud sessions can push branches but not tags, which is why releases follow the version number.

## Version 2, in Rust

The owner decided on 2026-12-29 to rewrite the app in Rust, for Windows only. It lives in `native/`, beside the current app, which gets no new features meanwhile. It must run on weak PCs with integrated graphics and still suit professional work: hardware decoding and encoding when they work, the processor when not, and no limits on quality. Small differences in looks are fine. Projects from the current app must open and look the same.

Steps: 1. a small trial that the owner compares with 1.4.0 on their PC, and the rewrite stops there if it isn't clearly better; 2. the engine (project files, edits, effects, sound, export), with frames compared to the current app's; 3. interface, AI tools and recording; 4. the switch.

| | |
| --- | --- |
| `. native/env.sh linux` | Fetches FFmpeg's libraries and sets the variables that cargo needs. Do this first |
| `cd native && cargo test` | Unit tests with 60,000 random edits |
| `motion-picture-pro --selftest .test/m/camA.mp4` | Edits, exports, and checks every frame and the sound. About a minute, no window. Needs a Vulkan driver, for example `mesa-vulkan-drivers` |
| `motion-picture-pro --probe out.txt files…` | Plays in the real window (use `xvfb-run`) and writes down how it went |
| `motion-picture-pro --measure file` | Speeds, for comparing PCs |
| `bash native/package.sh` | The Windows version, in `native/dist`. Needs `gcc-mingw-w64-x86-64`, `libclang-dev` and the target `x86_64-pc-windows-gnu` |

- Sound is the clock. Pictures that come too late are skipped, never the sound.
- `src/shaders.wgsl` uses the formulas of `src/render/glsl.ts` and `src/render/effects.ts`. Keep them equal.
- Decoded pictures are copied to normal memory and up again. That works on every chip. Keeping them on the chip would be faster, and can only be tested on the owner's PC.
- `.github/workflows/native.yml` builds and tests it on Windows. The program is an artifact of the run.

## Name

The app was called Reelwright until 1.1. The code still says `rw` in places (`window.__rw`, `RW_TEST`, `.rwproj`). Old projects and settings must keep working, so leave those names alone.
