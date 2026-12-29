import * as C from '../core/commands';
import { playhead, seq, setUI, toast, proj } from '../core/store';
import { fpsVal } from '../core/time';
import { importFiles } from '../media/library';
import { pause, play, player } from '../render/engine';
let rec: MediaRecorder | null = null;
export const recording = () => !!rec;
/** Record from the microphone while the timeline plays, then drop the take on a free audio track. */
export async function startVoiceover() {
  if (rec) return stopVoiceover();
  let st: MediaStream;
  try {
    st = await navigator.mediaDevices.getUserMedia({
      audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false },
    });
  } catch {
    return toast('No microphone was found, or Windows is blocking access. Check Settings, Privacy, Microphone.', 'error');
  }
  const at = playhead(),
    r = new MediaRecorder(st, { mimeType: 'audio/webm;codecs=opus', audioBitsPerSecond: 256000 }),
    parts: Blob[] = [],
    vol = player.volume;
  rec = r;
  r.ondataavailable = (e) => parts.push(e.data);
  r.onstop = async () => {
    st.getTracks().forEach((t) => t.stop());
    rec = null;
    setUI({ dialog: null });
    player.setVolume(vol);
    pause();
    try {
      const d = await window.rw.call('settings:get'),
        info = await window.rw.call('sys:info'),
        sep = info.platform === 'win32' ? '\\' : '/',
        f = `${d.recordDir || info.documents}${sep}Voice-over ${new Date().toISOString().slice(0, 19).replace(/[:T]/g, '-')}.webm`;
      await window.rw.call('fs:write', f, new Uint8Array(await new Blob(parts).arrayBuffer()));
      const ids = await importFiles([f]);
      if (ids.length) {
        C.addAtPlayhead(ids, at);
        toast('Voice-over added', 'ok');
      }
    } catch (e: any) {
      toast(`The recording could not be saved: ${e.message}`, 'error');
    }
  };
  r.start(1000);
  player.setVolume(0.15);
  setUI({ dialog: { type: 'recording', data: { t: performance.now() } } });
  play('program', 1);
  void seq;
  void fpsVal;
  void proj;
}
export const stopVoiceover = () => {
  if (rec && rec.state !== 'inactive') rec.stop();
};
