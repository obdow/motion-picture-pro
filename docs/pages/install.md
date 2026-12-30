# Install and update
Motion Picture Pro is free, open source, and runs on Windows 10 and 11.

## What you need

- 64-bit Windows 10 or 11
- A graphics card or integrated graphics with a current driver. Integrated graphics are enough. The app uses DirectX 12, which every chip since about 2015 has.
- About 700 MB of free disk space for the app, plus room for its media cache. The cache grows with your footage, so a drive with 20 GB or more free is comfortable.
- 8 GB of memory works for 1080p. For 4K, 16 GB is a better target.

An NVIDIA, AMD or Intel graphics chip also speeds up export. You don't need one: the app falls back to the processor.

## Install

1. Run `Motion-Picture-Pro-2-Setup` and follow the steps. It installs for your Windows account only, so it doesn't ask for an administrator password.
2. Windows may show a blue **Windows protected your PC** message, because the installer isn't signed. Check that you got the file from a source you trust, then choose **More info** and **Run anyway**.
3. Open Motion Picture Pro 2 from the Start menu or the desktop.

## Update

Close the app and run the newer installer. It replaces the old version and keeps your projects, settings and templates.

### Coming from version 1

Version 2 installs beside version 1 and leaves it alone. Remove version 1 yourself under **Settings > Apps** when you no longer need it.

- Your settings, shortcuts, recent projects and templates come along the first time version 2 starts. After that, each version has its own.
- Projects open in both. If you save a project in version 2, version 1 can still open it, but leaves out what it doesn't know, such as single words with their own font.
- A double-click on a project keeps opening version 1 while it's installed. To change that, right-click a project and choose **Open with**.
- Version 1's media cache holds background cut-outs, erased objects and stabilized clips that existing projects use. Keep the folder `%APPDATA%\Motion Picture Pro` while you need them.

## Uninstall

Use **Settings > Apps** in Windows. Your projects, recordings and settings are kept. To remove the settings and cache too, delete the folder `%APPDATA%\Motion Picture Pro 2`.

:::warn
Clearing the cache or deleting that folder also deletes finished background cut-outs and stabilized or smoothed clips. Projects that use them need those steps done again.
:::
