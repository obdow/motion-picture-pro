# Install and update
Motion Picture Pro is free, open source, and runs on Windows 10 and 11.

## What you need

- 64-bit Windows 10 or 11
- A graphics card or integrated graphics with a current driver. The app draws every frame with WebGL 2.
- About 1 GB of free disk space for the app, plus room for its media cache. The cache grows with your footage, so a drive with 20 GB or more free is comfortable.
- 8 GB of memory works for 1080p. For 4K, 16 GB is a better target.

An NVIDIA, AMD or Intel graphics chip also speeds up export. You don't need one: the app falls back to the processor.

## Install

1. Run `Motion-Picture-Pro-Setup` and follow the steps. It installs for your Windows account only, so it doesn't ask for an administrator password.
2. Windows may show a blue **Windows protected your PC** message, because the installer isn't signed. Check that you got the file from a source you trust, then choose **More info** and **Run anyway**.
3. Open Motion Picture Pro from the Start menu or the desktop.

## Update

Close the app and run the newer installer. It replaces the old version and keeps your projects, settings and templates.

### Coming from Reelwright

Motion Picture Pro was called Reelwright up to version 1.1. The first time you install it over an older copy:

- Setup removes the old Reelwright app and puts Motion Picture Pro in its place.
- Your settings, shortcuts, recent projects, templates, autosaves and downloaded speech models come along the first time the app starts.
- Projects ending in `.rwproj` still open. New projects end in `.mppro`.
- The old media cache stays where it was, because existing projects point to files in it.

## Uninstall

Use **Settings > Apps** in Windows. Your projects, recordings and settings are kept. To remove the settings and cache too, delete the folder `%APPDATA%\Motion Picture Pro`. If you upgraded from Reelwright, its old cache is in `%APPDATA%\Reelwright`.

:::warn
Clearing the cache or deleting that folder also deletes finished background cut-outs and stabilized or smoothed clips. Projects that use them need those steps done again.
:::
