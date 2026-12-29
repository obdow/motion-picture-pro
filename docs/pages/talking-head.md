# Edit a talking-head video
For videos where someone talks to the camera. Most of the cutting is done from the transcript, which is far quicker than hunting through footage.

## 1. Set up

Import your recording and drag it to the timeline. If you recorded sound separately, put that recording on its own audio track, slide it until a clap or the first word lines up, and mute the camera's track with **M**.

## 2. Transcribe

Open the {u:Captions} workspace and press {u:Transcribe timeline}. English works straight away. Other languages need a one-time [model download](#captions--languages). Everything runs on your PC.

![The Captions workspace showing the transcript on the left](shot:captions)

## 3. Cut by deleting words

- Drag across words you don't want and press {k:delete}. The matching footage is cut and the gap closes.
- {u:Remove fillers} takes out every "um" and "uh" at once.
- {u:Remove repeats} removes a word said twice in a row.
- Click a pause, shown as a time such as `2.9 s`, to tighten it.

Read it through once, then watch it. If a cut clips a word, drag that edge on the timeline.

## 4. Remove the remaining pauses

1. In the {u:Edit} workspace, select the clip and choose {m:Clip > Remove silence…}.
2. The pauses it would cut turn red on the timeline. Adjust {u:Quieter than} and {u:Longer than} until only real pauses are marked.
3. Press the cut button.

![Pauses marked in red on the timeline before cutting](shot:silence-full)

:::note
All unlocked tracks are cut together, so everything stays in sync. Do this before you add music, or lock the music track first.
:::

## 5. Make the voice sound good

Select the audio, open the {u:Audio} tab and click {u:Clear voice}. It reduces hiss, evens out loud and quiet parts, and softens harsh S sounds. If there's traffic, music or a loud room behind the voice, turn on {u:Voice isolation} as well.

## 6. Hide the jump cuts

Cutting pauses makes the picture jump. Pick one:

- **Punch in.** Select every other clip and set {u:Scale} to about 112%.
- **Cover it.** Put other footage on the track above.
- **Leave it.** Viewers are used to it.

## 7. Captions and chapters

- In the {u:Captions} workspace, press {u:Create captions} and pick a style on the right.
- For YouTube chapters, press {k:marker} at the start of each part and double-click the marker to name it. In {u:Deliver}, use {u:Copy YouTube chapters from markers} and paste the list into your description.

## 8. Export

Choose the {u:YouTube} preset. It sets the loudness to −14 LUFS, the level YouTube plays back at. If you'd rather upload captions as a separate file, turn off {u:Draw into the picture} and turn on {u:Also save an SRT file}.
