# Install and update
Motion Picture Pro is free, open source, and runs on Windows 10 and 11.

## What you need

- 64-bit Windows 10 or 11
- A graphics card or integrated graphics with a current driver. Integrated graphics are enough. The app uses DirectX 12, which every chip since about 2015 has.
- About 700 MB of free disk space for the app, plus room for its media cache. The cache grows with your footage, so a drive with 20 GB or more free is comfortable.
- 8 GB of memory works for 1080p. For 4K, 16 GB is a better target.

An NVIDIA, AMD or Intel graphics chip also speeds up export. You don't need one: the app falls back to the processor.

## Install

1. Run `Motion-Picture-Pro-Setup` and follow the steps. It installs for your Windows account only, so it doesn't ask for an administrator password.
2. Windows may show a blue **Windows protected your PC** message, because the installer isn't signed. Check that you got the file from a source you trust, then choose **More info** and **Run anyway**.
3. Choose your apps: **Motion Picture Pro**, the video editor, **Motion Graphics Pro** for titles and logos, or both.
4. Open them from the Start menu or the desktop.

### Install only one of them

Each app works without the other. Leaving one out saves little space, because they share most of their files.

- **Only the editor:** it shows and exports finished graphics, but you need Motion Graphics Pro to make or change them.
- **Change your mind:** run the installer again and tick what you want. An app that isn't ticked is removed. Your projects and settings stay.
- **Updates** keep your choice.

## Update

The app looks for a newer version once a day. When there is one, a button such as **Version 2.2.0 is available** appears at the top right. It never interrupts you.

1. Click the button to read what's new, then choose {u:Download}. You can keep editing meanwhile.
2. When the button says **Install version**, click it and choose {u:Close and install}. The app asks about unsaved changes, closes, and starts the installer.

Your projects, settings and templates stay as they are. The app checks that the download is exactly the published file before it offers to install it.

- **Look right now:** {m:Help > Check for updates}
- **Leave out a version:** {u:Skip this version}. The next one is announced again.
- **Turn it off:** {m:File > Preferences…}, {u:Look for new versions once a day}. [Privacy](#privacy) explains what this sends.

You can also download the newest installer yourself. Close the app and run it.

### Coming from version 1

Version 2 takes the place of version 1. The installer removes the old program, and leaves your projects, settings and caches alone. The same goes for the first betas, which were called Motion Picture Pro 2.

- Your settings, shortcuts, recent projects and templates come along the first time version 2 starts.
- Your projects open as before, also those that end in `.rwproj`.
- Version 1's media cache holds background cut-outs, erased objects and stabilized clips that existing projects use. Keep the folder `%APPDATA%\Motion Picture Pro` while you need them. Version 2 keeps its own settings in `%APPDATA%\Motion Picture Pro 2`.

## Uninstall

Use **Settings > Apps** in Windows. That removes both apps. To remove only one, [run the installer again](#install--install-only-one-of-them). Your projects, recordings and settings are kept. To remove the settings and cache too, delete the folder `%APPDATA%\Motion Picture Pro 2`.

:::warn
Clearing the cache or deleting that folder also deletes finished background cut-outs and stabilized or smoothed clips. Projects that use them need those steps done again.
:::
