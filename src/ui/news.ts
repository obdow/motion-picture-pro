/** Shown in the popup after an update, newest first. The full list lives in docs/pages/whats-new.md. */
export const NEWS: { v: string; items: { t: string; d: string }[] }[] = [
  {
    v: '1.4',
    items: [
      { t: 'Magic select', d: 'Click a person, pet, car or anything else to select it, then follow it through the clip.' },
      {
        t: 'New mask tools',
        d: 'Pen, lasso, brush, gradients, and masks from a color or brightness. Shapes can change over time.',
      },
      { t: 'Change part of the picture', d: 'Limit any effect or grade to a mask, or to everything outside it.' },
      { t: 'Find faces', d: 'Blur or pixelate every face in a clip in one step.' },
      { t: 'Erase objects', d: 'Take something out of the shot and fill in what was behind it.' },
      {
        t: 'Performance panel',
        d: 'See what your computer is doing, find out what slows playback down, and choose what the app does about it.',
      },
    ],
  },
];
