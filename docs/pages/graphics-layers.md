# Layers and compositions
Arrange, animate and combine the parts of a graphic.

## Add layers

- **Draw or write** in the picture with the tools above the layers. [More about shapes](#graphics-shapes).
- **Drag** video, pictures, sound or drawings from the {u:Media} panel.
- **Solid color** ({g:addSolid}), **adjustment layer** ({g:addAdjust}) and **null** ({g:addNull}) have buttons above the layers. The effects and colors of an adjustment layer change everything below it. A null is invisible, and others can follow it.

Drag a layer up or down in the list to change what covers what. {g:layerUp} and {g:layerDown} do the same.

## Show and animate settings

The arrow beside a layer's name shows all its settings. One key shows only what you need, for all selected layers:

| Key | Shows |
| --- | --- |
| {g:showPlace} | Position |
| {g:showScale} | Scale |
| {g:showTurn} | Rotation |
| {g:showSeen} | Opacity |
| {g:showPivot} | Pivot, the point that a layer turns and grows around |
| {g:showMoving} | Everything that has keyframes |
| {g:showFx} | Effects |
| {g:showMasks} | Masks |

**Click the clock** beside a setting to animate it. From then on, every change makes a keyframe at the playhead. Clicking the clock again removes them all. {g:prevKey} and {g:nextKey} jump between keyframes, and {g:easeKeys} makes the selected ones start and stop softly.

The graph, the ready-made movements and the paths are the same as in the editor: see [Movement and keyframes](#motion). Open the graph with {g:graph}.

## Move and trim in time

Drag a layer's bar to move it, or its edges to trim it. At the playhead, {g:layerIn} and {g:layerOut} move the start or the end of the layer there, {g:layerTrimIn} and {g:layerTrimOut} trim it, and {g:splitLayer} cuts it in two.

## Let a layer follow another one

Drag the spiral in the {u:Follows} column onto another layer, or choose one from the list. The layer now moves, turns and grows with it, and can still have movements of its own.

To move many layers as a group, add a null and let all of them follow it.

## Show a layer through another one

Under {u:Shows through}, choose another layer. This one is then only visible {u:Where it is visible}, {u:Where it is bright}, or the opposite of either. The other layer is hidden.

Use it for video inside letters: put the text above the video, then let the video show through the text.

## Compositions

A graphic can have several compositions, and one can be a layer in another. {g:nest} turns the selected layers into a composition, for example to give all of them one effect. Double-click it to open it. All compositions are listed at the top of the {u:Media} panel: double-click one to go there.

{g:compSettings} changes the size, frame rate, length and background. {g:grid} shows a checkerboard where the picture is transparent.
