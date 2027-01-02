# Motion Picture Pro

Free, open source (GPL-3.0-or-later) video editor for Windows 10 and 11, written in Rust, and **Motion Graphics Pro**, its second program for titles, logos and other graphics. Both are in `native/`, share nearly all code, and come with one installer. The person who owns this project is not necessarily a programmer: explain results in plain words, say what changed in the app, and say what was not tested.

`docs/pages/developers.md` explains the architecture and the project format. Read it before larger changes. `docs/pages/` is also the manual, so it tells you what every feature is supposed to do.

It must run on weak PCs with integrated graphics (the owner's PC has an integrated AMD GPU) and still suit professional work: hardware decoding and encoding when they work, the processor when not, and no limits on quality. Nothing is merged into `main` without asking.

## Commands

`bash build/setup-linux.sh` prepares a fresh Linux machine. Cloud sessions run it on start; the log is `/tmp/setup.log`.

| | |
| --- | --- |
| `. native/env.sh linux` | Fetches FFmpeg's libraries and sets the variables that cargo needs. Do this first, in every new shell |
| `cd native && cargo test` | Unit tests with 60,000 random edits |
| `motion-picture-pro files…`, `motion-graphics-pro files…` | The two apps. Works on Linux with `xvfb-run` and a Vulkan driver, for example `mesa-vulkan-drivers` |
| `motion-graphics-pro --selftest` | Draws, uses, exports and reads graphics. A few seconds |
| `--selftest .test/m/camA.mp4` | Edits, exports, and checks every frame and the sound. About a minute, no window |
| `--formats .test/m/camA.mp4` | Exports in every format and reads the files again |
| `--ai .test/m/person.mp4 .test/m/voice10.wav` | Runs every AI tool once |
| `--record folder` | Records two seconds of the screen in every way there is |
| `--plugin-test folder` | Tries every VST3 and OpenFX plug-in in a folder (`MPP_PICTURES=folder` saves what the video ones draw), and checks ours closely, which `bash native/testplug.sh linux` (or `windows`) builds into `native/dist/testplug` |
| `--probe out.txt files…` | Plays in the real window and writes down how it went. The editor also changes a graphic, and opens Motion Graphics Pro |
| `--measure file` | Speeds, for comparing PCs |
| `--update` | Looks for a newer version, without a window. `MPP_UPDATES=http://…/list.json` asks a server of your own, and then also installs |
| `xvfb-run bash native/wine.sh --selftest .test/m/camA.mp4` | The Windows version on Linux, with DirectX. After `package.sh app` |
| `node native/compare.mjs save` | Before a change to graphics: draws about 350 scenes and keeps the pictures. Without `save`, after it: draws them again and compares |
| `npm run docs` | Builds the guide, and reports labels, shortcuts, links or pictures that don't match the app |
| `npm run site` | Builds the website into `native/dist/site`, with the guide inside. Stops at broken links |
| `npm run format` and `cargo fmt` | GitHub refuses unformatted code |
| `bash native/package.sh` | The Windows version in `native/dist/app` and the installer. `bash native/package.sh app` skips the installer. Needs `gcc-mingw-w64-x86-64`, `libclang-dev`, `nsis` and `npm ci` |

`--ai` needs the engines for Linux, which are not in the repository: `libonnxruntime.so.1` from the npm package `onnxruntime-node`, and the two files of `sherpa-onnx-linux-x64` in a folder `speech` beside it. `MPP_AI` names that folder.

## Rules that keep it working

- **Edits** go through `App::patch`, `edit_seq` or `doc.edit()` with a name for undo. Timeline positions are whole frames, media positions are seconds, keyframes count from the start of the clip.
- **Preview and export share one compositor.** Keep it that way, so both look the same.
- **Interface text and the guide are checked against each other.** If you rename a button, update `docs/pages/*.md`. New features need a section in the guide.
- **Interface wording:** plain verbs, sentence case, no jargon, no exclamation marks. An error says what happened and what to do next.
- **Old projects and old looks may change**, also after the beta ended with 2.0.0. The owner confirmed that on 2026-12-31 and will say when it changes, so prefer the cleaner way over a compatible one, and don't ask again. Projects from 1.1 on still open today, and a unit test checks it, but it is no reason to hold something back. New fields in `model.rs` still need a default when they are missing, or projects of last week no longer open.
- **AI runs on DirectML and falls back to the processor.** `vision.rs` compares a test result from the graphics card before trusting it. Keep that check: some drivers return wrong numbers without an error.
- Don't commit anything from `vendor/`, `.test/`, `native/target/` or `native/dist/`.
- **Two programs, one library.** `src/main.rs` and `src/graphics.rs` only say which one runs, and `suite::graphics()` asks. In Motion Graphics Pro a clip is called a layer and a sequence a composition: `suite::words` changes the names of edits, and a command says with `fits` where it is of use. Its shortcuts are in `GRAPHICS` in `cmd.rs`, as in After Effects where possible. Shared texts must name the right program with `suite::name()`.
- People choose in the installer which of the two they want (`native/installer.nsi`). `HKCU\Software\Motion Picture Pro` remembers it for updates in `Picture` and `Graphics`, and nothing there means both. `/S /APPS=picture`, `graphics` or `both` chooses without a window. So neither program may need the other: `has_graphics` in `link.rs` asks first.
- A composition is a sequence with `graphic: true`, a length, and one clip on each track. `graphic.rs` has what layers can do: follow (`parent`), show through (`window`), order. `vector.rs` has shapes, and `paint.rs` draws them.
- **A graphic in the editor** is media with `comp`. `link.rs` reads the `.mgpro` or `.svg` file, and keeps its sequences and media in the project, marked with `owner`, so it also works when the file is gone. A thread looks at the files every 0.7 seconds. `doc.graphic` brings in a changed one without an undo step, and undo keeps the newest. The editor draws graphics itself, so both programs must be updated together, which the one installer does.
- The engine (`model`, `ops`, `plan`, `compose`, `player`, `export`, `mixer`, `vector`, `graphic`) does not know the interface (`ui/`). Keep it that way: egui, the interface library, is the youngest part and may have to be replaced one day.
- Sound is the clock. Pictures that come too late are skipped, never the sound.
- **Recording must survive small faults.** Windows reports every short gap in the sound as an error, and that once ended whole recordings at once. `record::harmless` sorts those out, lost devices are opened again, and a way to record the screen that gives up within 12 seconds is replaced by the next one. `last-recording.txt` in the settings folder says how the last recording went: ask for it when recording fails on somebody's PC.
- `src/levels.rs` measures sound for the large meters. The player only works them out while somebody looks at them.
- `src/stretch.rs` changes the speed of sound. The tests in `mixer.rs` measure tones, count beats and look for clicks at many speeds. Mix sound without gaps: a jump makes effects and changed speeds start over, which clicks and costs time.
- The older effects, transitions, looks and the first titles are in `assets/looks.json`, the newer effects in `assets/effects.json`, more titles and caption styles in `assets/titles.json`. The effects are written in GLSL and translated when the app starts. Run `compare.mjs` after changes to graphics, so that nothing changes by accident. Pictures of titles for the guide come from `TITLES_FOLDER=folder cargo test templates_fit`.
- An effect is data: settings, passes, presets, `grips` (what can be dragged in the picture), `heavy` and `past` (it needs earlier moments of the clip). `src/ui/effects.rs` draws the panel and the handles for all of them, and a unit test checks that presets and grips name real settings. New settings of an old effect need a usual value that changes nothing. Mix and blend mode are saved among the settings as `_mix` and `_blend`. A new effect needs a picture `docs/images/fx-<type>.webp`.
- Windows compiles the graphics programs with Microsoft's old compiler (FXC). It computes both sides of most conditions, so one program with many options becomes huge: the first `pack` took 13 seconds to compile and came out wrong on Windows' software graphics, while Linux showed nothing. Use `override` constants and several small programs. `MPP_HLSL=folder cargo test every_program` writes what the compiler gets.
- `src/pack.rs` packs pictures for the encoder on the graphics chip and compares some of them with the processor's result. When they differ, the export starts again with the processor. Keep that check, and keep both versions of the formulas equal.
- Decoded pictures are copied to normal memory and up again. That works on every chip. Keeping them on the chip would be faster, and can only be tested on the owner's PC.
- The window redraws only when something changes. Anything that asks for a redraw all the time costs weak PCs a lot, so look at the processor use of the idle app after changes.
- `patched/egui-wgpu` is egui's own library with one change: the window waits for other graphics work before it changes its size. Without it, resizing during playback crashed. So send work to the chip only with `Gpu::submit`, and carry the change over when egui is updated (see its README).
- A grade is a small graph (`src/nodes.rs`): every edit goes through its methods, which keep it whole, and a unit test makes random edits. A layer covers only what its nodes change. `src/ui/nodes.rs` draws it, `Compositor::grade` runs it.
- `src/motion.rs` steadies footage and makes frames in between. It searches movement in small gray pictures and moves the footage itself in up to 10 bits. `--motion test` checks both in 15 seconds, also in the self-test. FFmpeg's own filters for this only know 8 bits.
- Keyframes and ready-made movements are in `src/anim.rs`, titles with several styles in `src/rich.rs`, typing on the picture in `src/ui/typing.rs`. Old titles must keep their look: `TEXT_SUMS=file cargo test old_texts` writes checksums, so compare them from before and after a change to `paint.rs` or `fonts.rs`.
- The compiler is pinned in `rust-toolchain.toml`: version 1.101.0 with the MinGW linker makes programs that crash at the start on real Windows. `check-exe.py` finds that fault. Run it before trusting a newer compiler.
- AI models run in helper processes (`--helper`), so that a crash there never takes the editor along. `MPP_MODELS` and `MPP_AI` name the folders of models and engines when they are not beside the program.
- Microsoft's ONNX Runtime reports to Microsoft unless `ORT_DISABLE_TELEMETRY=1` is set before it starts. `main.rs` does that. The guide promises that nothing is sent, so check new versions of the engines for this.
- Sound plug-ins run in processes of their own, one for each file, and again one for exports (`src/plughost.rs`). `src/plugs.rs` keeps them ready, passes sound and settings, and turns one off that crashes or hangs. Their windows exist only on Windows, so try those with `wine.sh` and `MPP_VST3=folder`, on a display with one screen. The settings of all sound effects can have keyframes: while they move, built-in effects get new values every 8 samples, and `sound_effects_can_move` listens for clicks.
- Video plug-ins (OpenFX) become ordinary effects whose kind starts with `ofx:`, so keyframes, masks, presets and handles need nothing extra. `src/ofx.rs` speaks OpenFX in the helper process, `src/filmhost.rs` runs it there and passes pictures through shared memory, `src/films.rs` is the editor's side. Only the player's and the export's threads wait for a plug-in, never the window. In an export, a plug-in that fails stops the export. `MPP_OFX=folder` replaces the usual folders, and `MPP_LOUD=1` prints what a plug-in asked for and didn't get. Natron's free collection is a good test.
- `src/update.rs` finds newer versions in the list of published releases on GitHub. It needs the name `Motion-Picture-Pro-Setup-<version>.exe`, the tag `v<version>` and GitHub's checksum, so keep those. Versions that are out can't be repaired from here: a mistake in this file cuts their users off from updates, so try it with `--update` after every change. The guide promises that the question to GitHub says nothing about the user.
- `src/sherpa.rs` is made by bindgen from the header of sherpa-onnx. Don't edit it by hand.
- Captions move softly when their style says `smooth`. Styles from before don't, and must keep their look, which `old_texts` also covers. `CAPTIONS_PICTURE=file cargo test captions_move` draws all styles over time.
- The settings folder is still `%APPDATA%\Motion Picture Pro 2`, because version 1's folder has the name without the 2 and projects use caches in it.
- File dialogs can be answered in tests: `MPP_PICK` names a text file with one path per line.
- `src/ui/desk.rs` knows how the panels are arranged, without drawing anything: one tree for each window of each workspace, saved as a short text. `src/ui/dock.rs` draws it and does the dragging, menus and layouts. A new panel needs a line in `panels!`, a place in `home` and one in `dock::panel`. Ask `a.seen(Panel::…)` whether somebody sees it, never which workspace is open, and open it with `reveal`. Panels must cope with any size above the one in `panels!`.
- `src/work.rs` runs jobs in two lines, three light ones at a time and one heavy one. `src/ui/jobs.rs` lists them together with the exports. A new kind of job needs a sentence in `about` there, and should call `Task::set`, which also gives the time left.
- Panels can have windows of their own (`src/ui/windows.rs`). All windows are drawn in one go with the main one, and `egui`'s commands go to the window that is being drawn: name `ViewportId::ROOT` when the main one is meant. Windows tells only the window where a drag began about the mouse, so whatever takes something that was dragged asks `carried_to` and `let_go`. `MPP_SCREENS=file` pretends which screens there are, one per line: name, x, y, width, height. Two real ones for tests: Xorg with the `dummy` driver.
- `native/wine.sh` runs the Windows version here, with DirectX 12 and Microsoft's shader compiler, the window included. Use it after changes to graphics, before spending build minutes. It is still not Windows: sound, recording and fonts differ. The window also keeps half a core busy under Wine, even an empty one. On real Windows it rests at 0 %, which `--probe` measures.
- `.github/workflows/native.yml` builds it, installs it on real Windows and tries it there (`native/test-windows.ps1`). The installer is an artifact of the run.

## Big files

AI models and test footage are not in git. They are in the GitHub release named in `build/assets.json`, made by `.github/workflows/assets.yml`, and downloaded by `node build/get-assets.mjs`. **Never delete that release: the build needs it.** After changing `build/models/` or `tests/media/`, raise the number in `build/assets.json` and push. That starts the workflow, which takes a while, and builds fail until it is done.

Check the license of any new model or library before using it: it must allow use in a GPL app and commercial use of the results. Add it to `THIRD-PARTY.md`.

## Windows

The app is for Windows, but this machine is Linux. The GitHub machines have no graphics card, so these remain untested unless the owner reports on them: playback speed, AMD, NVIDIA and Intel encoding, DirectML speed, screen and game capture with PC sound, the GPU and disk graphs, and more than one screen, above all with different scales. Say so when a change touches them. Never claim something works on Windows from a Linux test.

The repository is public since 2026-12-30, so everything in it can be read by anyone. A build with the Windows tests takes about half an hour: batch changes instead of pushing each one. If GitHub's GraphQL is refused, use `gh api repos/{owner}/{repo}/actions/runs`. The tests print everything into the job log, because attached files may be blocked from a cloud session. Read the log instead of trusting the green check.

## Website

`site/` is the website: two pages, the comparison (`compare.json`) and `build.mjs`, which adds the guide. `.github/workflows/website.yml` puts it on GitHub Pages after a merge, and again when a release is published, because the download button names the newest published version. Don't link to `releases/latest`: GitHub leaves out betas there and would show the release with the AI models.

The comparison makes claims about other companies' products. Take them only from the makers' own pages, list those as sources, say what the others do better, and change the date in `checked` when you have checked them again. The pictures of the app come from `docs/images` and must show the current version.

## Releasing

1. Raise `version` in `native/Cargo.toml` and `native/Cargo.lock` (`cargo check` updates the lock file). Fixes raise the last number (2.0.1), new features the middle one (2.1.0). A version like `2.1.0-beta.1` is marked as a pre-release. A published version never changes, so every update needs a new number.
2. Add a part at the top of `docs/pages/whats-new.md`. It becomes the text of the release (`node native/release-notes.mjs` shows it).
3. Update the guide, the website and `README.md`, and add pictures to `docs/images` if a feature is new.
4. Merge to `main`. The workflow "Version 2" builds the installer, tries it on Windows, and prepares a **draft** release (`native/release.sh`). As long as it is a draft, later merges replace the installer and the source it points to. The owner publishes it.

Cloud sessions can push branches but not tags, which is why releases follow the version number.

## History and names

Version 1 (Electron, up to 1.4.0) was replaced by the version in Rust and removed on 2026-12-30. Its last state is commit `073f0ae`. The app was called Reelwright until 1.1: old projects end in `.rwproj` and say `reelwright` inside. The app also takes over settings and templates of version 1. Keep both working.
