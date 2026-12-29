// Where tests find things. Everything lives in .test/ next to the code; set MPP_TEST to use another folder.
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
const fwd = (p) => p.split(path.sep).join('/');
export const ROOT = fwd(path.resolve(import.meta.dirname, '..'));
export const TEST = fwd(process.env.MPP_TEST || path.join(ROOT, '.test')) + '/';
for (const d of ['out', 'shots', 'ud']) fs.mkdirSync(TEST + d, { recursive: true });
/** The Electron to run: RW_ELECTRON, or the one npm installed. */
export const electron = () => process.env.RW_ELECTRON || createRequire(import.meta.url)('electron');
/** The app to open: this project. Empty when RW_ELECTRON is a packaged copy, which finds its own. */
export const APP = process.env.RW_APP ?? (process.env.RW_ELECTRON ? '' : ROOT);
