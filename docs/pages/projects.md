# Save, back up and share projects
Keep your work safe, and move it between computers.

## What a project file is

An `.mppro` file holds your edit: cuts, effects, titles, captions and settings. It doesn't contain your footage. It only records where the files are, so keep them in place.

Projects from Reelwright (`.rwproj`) open the same way.

## Autosave and recovery

While there are unsaved changes, the app keeps an autosave every 45 seconds, and the last 20 for each project. They're separate from your own file, so they never overwrite it.

- **After a crash,** the app offers the latest one the next time it starts. Save it to keep it.
- **To go back to an earlier version,** choose {m:File > Open an autosave…}.

Autosaves protect you from crashes, not from a failed drive. Back up your projects and footage as well.

## Move a project to another PC

1. Choose {m:File > Collect project files…}.
2. Choose {u:Media used in sequences} to leave out what you didn't use, or {u:Everything imported}.
3. Pick a drive or folder.

You get one folder with the project, all its media and any finished cut-outs. Copy it anywhere and open the project inside. Fonts aren't included, so install the same ones on the other PC.

## Share a timeline with other editors

To send an edit to Premiere Pro or DaVinci Resolve, see [Film and client projects](#client-work--work-with-premiere-pro-or-davinci-resolve).

## Where things are kept

| What | Where |
| --- | --- |
| Settings, templates, autosaves | `%APPDATA%\Motion Picture Pro 2` |
| Media cache | The same folder, unless you moved it in Preferences |
| Screen and webcam recordings | `Videos\Motion Picture Pro recordings` |
| Voice-overs | `Documents` |
| Downloaded speech models | `%APPDATA%\Motion Picture Pro 2\models` |

Paste a path that starts with `%APPDATA%` into the address bar of a Windows folder to open it.
