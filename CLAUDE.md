# Motion Picture Pro

Free, open source (GPL-3.0-or-later) video editor for Windows 10 and 11. The person who owns this project is not necessarily a programmer: explain results in plain words, say what changed in the app, and say what was not tested.

**The app is version 2, in Rust, in `native/`** (see "Version 2, in Rust" below). Version 1.4 (Electron, TypeScript, React, in `src/` and `electron/`) gets no more changes: the owner decided on 2026-12-30 not to maintain it. Its code stays for now, because the guide's builder, `port-effects.mjs` and `compare.mjs` read it. The sections up to "Windows" are about version 1.4, except for the wording rules and that old projects must open.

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
- **The app sends nothing.** Microsoft's ONNX Runtime reports to Microsoft unless `ORT_DISABLE_TELEMETRY=1` is set before its process starts. `electron/main.ts` does that at the top. This machine may have the variable set already, so remove it when you test this, and check new versions of the engines.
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

1. Raise `version` in `native/Cargo.toml` and `native/Cargo.lock` (`cargo check` updates the lock file). A version like `2.0.0-beta.2` is marked as a pre-release.
2. Add a part at the top of `native/guide/whats-new.md`. It becomes the text of the release (`node native/release-notes.mjs` shows it), and the guide contains it.
3. Update the guide and `README.md`, and add pictures if a feature is new.
4. Merge to `main`. The workflow "Version 2" builds the installer, tries it on Windows, and prepares a **draft** release (`native/release.sh`). As long as it is a draft, later merges replace the installer and the source it points to. The owner publishes it.

Cloud sessions can push branches but not tags, which is why releases follow the version number. The old app builds only by hand: workflow "Version 1".

## Version 2, in Rust

The owner decided on 2026-12-29 to rewrite the whole app in Rust, for Windows only, and it was merged into `main` on 2026-12-30. It lives in `native/`. It must run on weak PCs with integrated graphics and still suit professional work: hardware decoding and encoding when they work, the processor when not, and no limits on quality. Small differences in looks are fine. Projects from version 1 must open and look the same. Nothing is merged into `main` without asking.

| | |
| --- | --- |
| `. native/env.sh linux` | Fetches FFmpeg's libraries and sets the variables that cargo needs. Do this first, in every new shell |
| `cd native && cargo test` | Unit tests with 60,000 random edits |
| `motion-picture-pro files…` | The app. Works on Linux with `xvfb-run` and a Vulkan driver, for example `mesa-vulkan-drivers` |
| `--selftest .test/m/camA.mp4` | Edits, exports, and checks every frame and the sound. About a minute, no window |
| `--formats .test/m/camA.mp4` | Exports in every format and reads the files again |
| `--ai .test/m/person.mp4 .test/m/voice10.wav` | Runs every AI tool once |
| `--record folder` | Records two seconds of the screen in every way there is |
| `--probe out.txt files…` | Plays in the real window and writes down how it went |
| `--measure file` | Speeds, for comparing PCs |
| `xvfb-run bash native/wine.sh --selftest .test/m/camA.mp4` | The Windows version on Linux, with DirectX. After `package.sh app` |
| `node native/compare.mjs` | Draws the same projects with both versions and compares the pictures |
| `node build/make-docs.mjs native` | The guide for version 2. Checks its labels and shortcuts against `native/src` |
| `bash native/package.sh` | The Windows version in `native/dist/app` and the installer. `bash native/package.sh app` skips the installer. Needs `gcc-mingw-w64-x86-64`, `libclang-dev`, `nsis` and `npm ci` |

- The engine (`model`, `ops`, `plan`, `compose`, `player`, `export`, `mixer`) does not know the interface (`ui/`). Keep it that way: egui, the interface library, is the youngest part and may have to be replaced one day.
- Sound is the clock. Pictures that come too late are skipped, never the sound.
- `src/stretch.rs` changes the speed of sound. The tests in `mixer.rs` measure tones, count beats and look for clicks at many speeds. Mix sound without gaps: a jump makes effects and changed speeds start over, which clicks and costs time.
- `src/shaders.wgsl` uses the formulas of `src/render/glsl.ts`. The effects are translated from `src/render/effects.ts` by `port-effects.mjs`. Keep them equal, and run `compare.mjs` after changes.
- Windows compiles the graphics programs with Microsoft's old compiler (FXC). It computes both sides of most conditions, so one program with many options becomes huge: the first `pack` took 13 seconds to compile and came out wrong on Windows' software graphics, while Linux showed nothing. Use `override` constants and several small programs. `MPP_HLSL=folder cargo test every_program` writes what the compiler gets.
- `src/pack.rs` packs pictures for the encoder on the graphics chip and compares some of them with the processor's result. When they differ, the export starts again with the processor. Keep that check, and keep both versions of the formulas equal.
- Decoded pictures are copied to normal memory and up again. That works on every chip. Keeping them on the chip would be faster, and can only be tested on the owner's PC.
- The window redraws only when something changes. Anything that asks for a redraw all the time costs weak PCs a lot, so look at the processor use of the idle app after changes.
- `patched/egui-wgpu` is egui's own library with one change: the window waits for other graphics work before it changes its size. Without it, resizing during playback crashed. So send work to the chip only with `Gpu::submit`, and carry the change over when egui is updated (see its README).
- Keyframes and ready-made movements are in `src/anim.rs`, titles with several styles in `src/rich.rs`, typing on the picture in `src/ui/typing.rs`. Old titles must keep their look: `TEXT_SUMS=file cargo test old_texts` writes checksums, so compare them from before and after a change to `paint.rs` or `fonts.rs`.
- `assets/looks.json` is made by `port-effects.mjs`. Titles and caption styles that only version 2 has are in `assets/titles.json`. Their pictures for the guide come from `TITLES_FOLDER=folder cargo test templates_fit`.
- The compiler is pinned in `rust-toolchain.toml`: version 1.101.0 with the MinGW linker makes programs that crash at the start on real Windows. `check-exe.py` finds that fault. Run it before trusting a newer compiler.
- AI models run in helper processes (`--helper`), so that a crash there never takes the editor along. `MPP_MODELS` and `MPP_AI` name the folders of models and engines when they are not beside the program.
- Microsoft's ONNX Runtime reports to Microsoft unless `ORT_DISABLE_TELEMETRY=1` is set before it starts. `main.rs` does that. The guide promises that nothing is sent, so check new versions of the engines for this.
- `src/sherpa.rs` is made by bindgen from the header of sherpa-onnx. Don't edit it by hand.
- File dialogs can be answered in tests: `MPP_PICK` names a text file with one path per line.
- `native/wine.sh` runs the Windows version here, with DirectX 12 and Microsoft's shader compiler, the window included. Use it after changes to graphics, before spending build minutes. It is still not Windows: sound, recording and fonts differ. The window also keeps half a core busy under Wine, even an empty one. On real Windows it rests at 0 %, which `--probe` measures.
- `.github/workflows/native.yml` builds it, installs it on real Windows and tries it there (`native/test-windows.ps1`). The installer is an artifact of the run.

## Name

The app was called Reelwright until 1.1. The code still says `rw` in places (`window.__rw`, `RW_TEST`, `.rwproj`). Old projects and settings must keep working, so leave those names alone.
