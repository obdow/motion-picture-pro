import { contextBridge, ipcRenderer, webUtils } from 'electron';
const CH = new Set([
  'settings:get',
  'settings:set',
  'help:open',
  'sys:info',
  'sys:encoders',
  'dlg:open',
  'dlg:save',
  'fs:read',
  'fs:write',
  'fs:exists',
  'fs:show',
  'fs:open',
  'fs:expand',
  'fs:find',
  'fs:tmp',
  'fs:rm',
  'fs:append',
  'fs:finish',
  'fs:mkdir',
  'media:probe',
  'media:job',
  'media:cancel',
  'media:still',
  'cache:info',
  'cache:clear',
  'cache:set',
  'auto:save',
  'auto:list',
  'auto:crashed',
  'auto:clear',
  'app:close',
  'app:title',
  'app:fullscreen',
  'app:external',
  'export:start',
  'export:cancel',
  'export:msg',
  'vision:focus',
  'vision:matte',
  'vision:stop',
  'vision:segment',
  'vision:follow',
  'vision:erase',
  'vision:hold',
  'perf:start',
  'perf:stop',
  'perf:info',
  'speech:speakers',
  'rec:sources',
  'rec:pick',
  'rec:begin',
  'rec:end',
  'rec:dir',
  'rec:wrap',
  'collect:run',
  'collect:stop',
  'pv:list',
  'pv:clear',
  'tpl:get',
  'tpl:set',
  'speech:models',
  'speech:download',
  'speech:transcribe',
  'speech:clean',
  'speech:stop',
]);
const EV = new Set([
  'job',
  'perf',
  'export',
  'close-request',
  'open-project',
  'export-job',
  'export-cancel',
  'export-msg',
  'rec-stop',
]);
contextBridge.exposeInMainWorld('rw', {
  call: async (ch: string, ...a: any[]) => {
    if (!CH.has(ch)) throw new Error('Unknown call ' + ch);
    const r = await ipcRenderer.invoke(ch, ...a);
    if (r.err) throw new Error(r.err);
    return r.ok;
  },
  on: (ch: string, fn: (d: any) => void) => {
    if (EV.has(ch)) ipcRenderer.on(ch, (_e, d) => fn(d));
  },
  exportEvent: (d: any) => ipcRenderer.send('export-event', d),
  pathOf: (f: File) => webUtils.getPathForFile(f),
});
// Raw frame ports are handed over with a transfer so large buffers skip the context bridge.
window.addEventListener('message', (e) => {
  if (e.source === window && (e.data?.rwPort === 'frames' || e.data?.rwPort === 'encode'))
    ipcRenderer.postMessage(e.data.rwPort, e.data.spec, [e.ports[0]]);
});
