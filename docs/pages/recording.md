# Record your screen, webcam and voice
Capture your screen, a game, a webcam and a microphone, each as its own clip.

Press {k:record}, or use the record button in the media panel.

## Choose what to record

| Setting | Notes |
| --- | --- |
| {u:Screen} | A whole screen or one window. Press {u:Refresh} if you just opened the window |
| {u:PC sound} | Everything you'd hear from your speakers. The bar beside it moves when something plays |
| {u:Frame rate} | 60 for games, 30 for tutorials. Any number up to 1000 works, as far as your screen and PC keep up |
| {u:Webcam} | Recorded separately, so you can move or resize it later |
| {u:Microphone} | Recorded separately, so you can clean it up without touching the game sound. Speak, and its bar should move |
| {u:Hide Motion Picture Pro while recording} | Keeps the app out of the picture |
| {u:Countdown} | Seconds until it starts. 0 starts right away |

You don't have to record a screen. Turn it off to record just a webcam, a microphone or the PC sound.

![The Record window with its extra options open](shot:record)

### More options

| Setting | Notes |
| --- | --- |
| {u:Mouse pointer} | Turn it off for games and films |
| {u:Area} | {u:Part of it} records a rectangle. Drag over the picture, or type the numbers |
| {u:Size} | Makes the video smaller while it records. {u:As on screen} is the sharpest |
| {u:Quality} | {u:Good} suits most recordings. {u:Own bit rate} takes any number |
| {u:Format} | {u:H.264, plays everywhere} is the safe choice. H.265 and AV1 make smaller files and need a newer PC |
| {u:Encode with} | The graphics chip leaves more of the processor for the game. Choose {u:Processor} if a recording comes out damaged |
| {u:Listen to} | Which speakers or headphones to record |
| {u:PC sound track} | Puts PC sound on a track of its own |
| {u:Webcam size}, {u:Webcam rate} | What to ask of the webcam. It uses the closest it can do |
| {u:Stop after} | Ends the recording by itself after some minutes |

## Start and stop

Press {u:Start recording}. After the countdown, everything records at once.

Press **Ctrl+Shift+F9** from anywhere to stop. If another app already uses that shortcut, the app tells you, and you can stop from its own window.

While it records, the window shows the levels of your sound. If a microphone or headset disconnects, the recording goes on, that sound is silent for a while, and it continues once the device is back.

## Where it goes

Each source is saved as its own file in **Videos\Motion Picture Pro recordings**, then placed on its own track, lined up and linked. A webcam recorded with a screen starts in the bottom-right corner.

Files are written to disk as you record. If the PC crashes, look in that folder: a file with `.recording` in its name usually still plays, and you can import it.

## If something goes wrong

- **It stops right after the start:** the app tries the next way to record by itself. If that doesn't help, [send us](https://github.com/obdow/motion-picture-pro/issues) the file `last-recording.txt` from `%APPDATA%\Motion Picture Pro 2`. It says what happened. It can contain the names of your devices and folders, so look through it first.
- **The game is black:** switch it to borderless window mode.
- **No microphone or webcam:** check Windows **Settings > Privacy & security > Camera** and **Microphone**, and close other apps using them.
- **It stutters:** choose 30 fps, or lower the game's graphics settings. Recording and the game share the graphics chip.
- **Other people's voices are missing from a call:** turn on {u:PC sound}.

## When to use OBS Studio

[OBS Studio](https://obsproject.com) is a free, open source program made only for recording and streaming. Use it when you need:

- live streaming
- scenes that you switch between while you record
- games that don't record here, even in borderless window mode
- filters on your microphone or webcam while you record

Record to **MKV** or **Hybrid MP4** in OBS, so that a crash can't ruin the file. Then drag the file into the media panel. If a file has several sound tracks, Motion Picture Pro uses only the first one, so send everything you need to track 1.

:::warn
Tell people before you record them. Many places require it.
:::
