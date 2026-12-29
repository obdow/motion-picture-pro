# Get a film look
Work in this order: fix, match, then style. A look applied to uncorrected footage never sits right.

## 1. Tell the app what you shot

Phone HDR and most tagged footage is converted automatically. Log footage from a camera usually isn't tagged, so it looks gray and flat.

1. In the media panel, select the clips from one camera.
2. Right-click and choose {m:Interpret footage…}.
3. Set {u:Camera color} to your camera's format, such as {u:Sony S-Log3, S-Gamut3.Cine} or {u:DJI D-Log}.

The picture snaps to normal contrast. If your camera isn't listed, load its conversion LUT as the {u:Input LUT} instead.

## 2. Correct each shot

Open the {u:Color} workspace and select a clip. Watch the {u:RGB parade}: it shows how much red, green and blue there is from dark to bright.

![The Color workspace](shot:color)

1. {u:Exposure} until skin looks right.
2. {u:Contrast} until the darkest parts sit just above 0 and the brightest just below 100.
3. {u:Temperature} and {u:Tint} until something gray or white in the picture looks neutral. On the parade, its three colors line up.
4. {u:Highlights} and {u:Shadows} to bring back detail.

## 3. Match the shots

Pick your best shot as the reference and match the others to it. See [Match one shot to another](#color--match-one-shot-to-another).

## 4. Add the look on top

Use an adjustment layer, so one look covers everything and you can change your mind later:

1. In the {u:Effects} tab, under **Layers**, drag {u:Adjustment layer} to the track above your footage. Stretch it over the whole scene.
2. Select it, open {u:Color} and click a look on the left, or build your own.
3. Lower its {u:Opacity} in the inspector to soften the effect. Around 60% is often plenty.

What usually reads as "film":

- Lift the darkest point of the main curve slightly, so blacks aren't quite black.
- Bend the curve into a gentle S.
- Push {u:Shadows} a little toward blue-green and {u:Highlights} a little toward orange.
- Take {u:Saturation} down to 85 or 90.

## 5. Finish with texture

On the same adjustment layer, add {u:Film grain} at 10 to 20, a light {u:Vignette}, and {u:Letterbox bars} at 2.39 if you want the wide frame. For movement that feels like cinema, edit at 23.976 fps.

Every look is pictured in [Looks and titles](#looks-and-titles).
