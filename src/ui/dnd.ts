import type { Clip } from '../core/types';
export type Drag =
  | { type: 'media'; ids: string[] }
  | { type: 'effect'; id: string }
  | { type: 'trans'; id: string; audio?: boolean }
  | { type: 'gen'; kind: 'text' | 'solid' | 'adjustment' | 'shape'; extra?: Partial<Clip> }
  | null;
export const drag: { cur: Drag } = { cur: null };
export const startDrag = (d: Drag) => (e: React.DragEvent) => {
  drag.cur = d;
  e.dataTransfer.effectAllowed = 'copy';
  e.dataTransfer.setData('text/plain', 'rw');
};
export const endDrag = () => {
  drag.cur = null;
};
