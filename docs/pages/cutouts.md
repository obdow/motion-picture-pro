# Cut-outs
Put a person or object in front of something else.

| Your footage | Use |
| --- | --- |
| Shot in front of a green or blue screen | [Green screen key](#cutouts--green-screen) |
| A person, in front of anything | [Remove background](#cutouts--remove-a-background-without-a-green-screen) |
| A pet, car or product | [Magic select](#masks--magic-select) |
| Any fixed area | [A drawn mask](#masks--draw-a-mask) |

Put the clip on a track **above** whatever should appear behind it.

## Green screen

1. Add {u:Green screen key} to the clip.
2. Beside {u:Screen color}, press {u:Pick} and click the green in the picture, close to the person.
3. Switch {u:View} to {u:Matte}. White is kept and black is removed. You want solid white on solid black.
4. Raise {u:Tolerance} until the background is black. If the person starts to fade, raise {u:Clean white}.
5. Switch back to {u:Result}. If edges look green, raise {u:Spill removal}. If there's a thin outline, raise {u:Shrink edge} slightly.

Even lighting on the screen matters more than any setting. Mask out light stands and corners first.

## Remove a background without a green screen

1. Trim the clip to the part you'll use. Only that part is processed, which saves a lot of time.
2. Choose {m:Clip > Remove background…}.
3. Pick {u:Faster}, or {u:Finer edges} for hair and fine detail.

It runs in the background and can take several times the clip's length. When it finishes, open {u:Background} in the inspector:

- {u:Person only} removes everything else.
- {u:Blurred background} keeps the room but blurs it, like a portrait photo.
- {u:Background only} hides the person. Use it to put text *behind* someone: place the title between two copies of the clip, with the person-only copy on top.

{u:Trim edge} and {u:Edge softness} clean up the outline.

This is made for people, and works best from the waist up. For anything else, use [magic select](#masks--magic-select).

## Anything else

For pets, cars, products and anything that isn't a person, use [magic select](#masks--magic-select) and {u:Cut it out}.
