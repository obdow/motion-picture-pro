# Sound
Viewers forgive an average picture sooner than bad sound.

![The Audio workspace with the mixer and ducking](shot:audio)

## Set levels on the timeline

- **Volume:** drag the yellow line on an audio clip.
- **Change over time:** Ctrl-click the line to add a point, then drag it. Ctrl-click a point to remove it.
- **Fades:** select the clip and drag the white dots at its top corners.
- **Avoid clicks at a cut:** drag a crossfade onto it from the {u:Transitions} tab.

## Good target levels

| Sound | Peaks around |
| --- | --- |
| Voice | −12 to −6 dB |
| Music under a voice | −30 to −20 dB |
| Music alone | −12 to −6 dB |
| Everything together | Below −1 dB |

If the light above a meter turns red, it was too loud. Lower something, or add a {u:Limiter} to the master.

## Fix a voice

Select the clip and open its {u:Audio} settings.

1. **One click:** {u:Clear voice} for most recordings, or {u:Podcast} for a fuller, more even sound.
2. **Noisy background:** turn on {u:Voice isolation}. It removes music, traffic and room noise. Turn it on before you judge anything else.
3. **Steady hum or hiss only:** {u:Noise reduction} is gentler than isolation.
4. **Voice in one ear:** set {u:Channels} to {u:Left only} or {u:Right only}.

{u:Phone call} and {u:Large hall} are special effects, not repairs.

## Lower music under speech

This is called ducking. The music drops when someone speaks and comes back afterward.

1. In the {u:Audio} workspace, click the **music** track's name in the mixer. Its settings open in {u:Sound settings}.
2. Under {u:Ducking}, turn on {u:Lower this track}.
3. Set {u:Listen to} to the track with the voice.
4. Adjust {u:Lower by}. 12 dB is a good start.

If the music pumps up and down between words, raise {u:Fade up}. If it doesn't react, lower {u:Trigger level}.

## The mixer

Each strip controls a whole track: pan, fader, mute (**M**), solo (**S**) and effects (**FX**). Double-click a fader to return to 0 dB.

Click a track's name or **FX** to change every clip on it the same way. Its effects open in the panel {u:Sound settings}, where {u:Clip} and {u:Track} switch between the selected clip and a whole track. The chosen track is yellow in the mixer and in the timeline. Without a chosen track, that is the one of the selected clip.

The number above each meter is its highest peak since playback began. It turns red above 0 dB. Click it to start over. The lines beside a meter mark dB.

Each effect is described in [Audio effects](#audio-effects).

## Check your sound with the large meters

{u:Meters} in the {u:Master} strip shows them beside the mixer. With little room, only the first ones appear. They are [a panel of their own](#workspace--arrange-the-panels), so you can make it larger or move it to see all three.

![Loudness, spectrum and stereo beside the mixer](shot:levels)

**{u:Loudness}** is measured in LUFS, which is how platforms measure volume. Choose your target at the top.

| Number | Meaning |
| --- | --- |
| {u:Average} | Everything since playback began. Compare this one with your target. It turns green when it's close |
| {u:3 seconds}, {u:Now} | The last moments, to compare one part with another |
| {u:True peak} | The highest point of the finished sound wave. Stay below −1 dB |
| {u:Range} | How far quiet and loud parts lie apart. Speech is often below 8, films are higher |

{u:Check whole timeline} measures everything without playing it. {u:Loudest} jumps to the loudest part. If places are above 0 dB, click their number to go through them.

You don't have to hit the target by hand: choose a {u:Loudness} target when you export.

**{u:Spectrum}** shows low tones on the left and high ones on the right. A tall bar at 50 or 60 Hz that never moves is hum.

**{u:Stereo}** draws left and right as a cloud. An upright line is mono. If the dot below it goes under 0, parts of the sound disappear on a phone. Choose {u:Hear mono} to check that. The other choices play only one side, or only what differs between them. They change what you hear, never the export.

## Use your own plug-ins

Many makers offer sound effects as VST3 plug-ins, free and paid. You can use them on a clip, a track or the whole mix, next to the built-in effects.

1. Install the plug-in with its own installer. Motion Picture Pro looks in the usual folder, `C:\Program Files\Common Files\VST3`.
2. In the {u:Audio} settings of a clip, or behind **FX** in the mixer, choose {u:Add effect} > {u:Plug-in…}. The first time, it takes a moment to look at every plug-in.
3. Pick one. {u:Open its window} shows the plug-in as its maker designed it, with its presets.

Settings that you change in its window appear in the panel too. Click the diamond beside one to [animate it](#motion--animate-with-keyframes). The button beside it lists all the others.

- **It isn't in the list:** open {m:File > Plug-ins…}. {u:Files that can't be used} says why, and under {u:Folders} you can add another folder.
- **A plug-in crashes:** the editor and your project are safe, because plug-ins run on their own. The sound goes on without it until you click {u:Start it again}.
- **A project from another PC:** if a plug-in is missing, its settings are kept, and the sound plays without it. Before you export, install it or turn it off.

Only 64-bit VST3 effects work. Older VST2 plug-ins, and instruments that make notes, don't.

## Record a voice-over

1. Put the playhead where you want to start.
2. Press the microphone button above the media panel.
3. Speak while the video plays. Its sound is turned down as you record, but use headphones to keep it out of the microphone.
4. Press {u:Stop and add}.

The recording is placed at the playhead and saved in your Documents folder.
