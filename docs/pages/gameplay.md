# Record and edit gameplay
Record the game, your webcam and your voice at once, each on its own track.

## 1. Record

1. Set the game to **borderless window** mode. Exclusive full-screen games often record as black.
2. Press {k:record}, or the round record button in the media panel.
3. Turn on {u:Record a screen, window or game} and pick the screen or the game's window.
4. Leave {u:PC sound} on for game audio. Choose your {u:Webcam} and {u:Microphone}.
5. Choose 60 fps and press {u:Start recording}.
6. Press **Ctrl+Shift+F9** from anywhere, even inside the game, to stop.

The recording lands on your timeline with the webcam already in the bottom-right corner. In an empty project, the sequence takes the size of your screen.

:::note
Do a ten-second test before a long session, and play it back. Check that you can hear the game and your voice.

If you also stream, or your game stays black, record with OBS Studio and [import the file](#recording--when-to-use-obs-studio).
:::

## 2. Cut it down

Long recordings need a different approach from scripted video:

1. Watch at double speed: press {k:jklL} twice.
2. Press {k:marker} whenever something good happens.
3. Go back through the markers with {k:prevEdit} and {k:nextEdit}, and split around each good part with {k:splitAll}.
4. Delete the rest with {k:rdelete}.

Because the game, webcam and voice are linked, they're selected and moved together. Hold Alt and click to select just one.

## 3. Adjust the webcam

Select the webcam clip and drag it in the picture. In the inspector:

- {u:Round corners}, under {u:Crop}, softens the edges.
- Add {u:Outline} or {u:Drop shadow} from the {u:Effects} tab to lift it off the game.
- To show only yourself, without the room behind you, choose {m:Clip > Remove background…}.

## 4. Balance the sound

In the {u:Audio} workspace, name your tracks and set levels. Then select the game's track and turn on ducking, listening to your voice, so the game dips whenever you talk. See [Lower music under speech](#audio--lower-music-under-speech).

## 5. Slow down the best moment

Split around the moment, select it, and open the {u:Speed} tab. Try the {u:Bullet} ramp, or set 50%. At 60 fps, half speed stays smooth in a 30 fps video.

## 6. Export

Use {u:YouTube} for 1080p or {u:YouTube 4K}. For clips, follow [Turn a video into Shorts](#shorts) and set {u:Follow} to {u:Movement only}.
