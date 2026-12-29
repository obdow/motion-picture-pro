import type { Project, Sequence } from '../core/types';
import AudioWorker from './worker?worker';
import type { MixStatus } from './mixer';
import { SR } from './dsp';
const WORKLET = `class P extends AudioWorkletProcessor{constructor(){super();this.q=[];this.o=0;this.e=-1;this.u=0;this.st=0;this.w=0;this.port.onmessage=e=>{const d=e.data;if(d.port){this.p=d.port;this.p.onmessage=m=>{if(m.data.epoch===this.e)this.q.push(m.data)};return}this.e=d.epoch;this.q=[];this.o=0;this.u=0;this.st=0;this.w=0}}
process(_,outs){const[L,R]=outs[0];let i=0;const n=L.length;while(i<n&&this.q.length){const b=this.q[0];if(!this.st){this.st=1;this.port.postMessage({epoch:this.e,start:(currentFrame+i)/sampleRate})}const k=Math.min(n-i,b.L.length-this.o);L.set(b.L.subarray(this.o,this.o+k),i);(R||L).set(b.R.subarray(this.o,this.o+k),i);this.o+=k;i+=k;this.u+=k;if(this.o>=b.L.length){this.q.shift();this.o=0;this.p.postMessage({epoch:this.e,used:this.u})}}if(i<n&&this.st&&this.e>=0){this.w+=n-i;this.port.postMessage({epoch:this.e,gap:(n-i)/sampleRate})}return true}}registerProcessor('rw-out',P)`;
export interface Meter {
  m: Record<string, [number, number]>;
  out: [number, number];
  lufs: [number, number, number];
}
/** Owns the audio device. The sample clock it exposes is what video follows during playback. */
export class Player {
  worker = new AudioWorker();
  private ac: AudioContext | null = null;
  private node: AudioWorkletNode | null = null;
  private epoch = 0;
  private t0 = 0;
  private rate = 1;
  private startAt = -1;
  private gap = 0;
  private wall = 0;
  private calls = new Map<
    string,
    { res: (v: any) => void; rej: (e: any) => void; chunk?: (d: Float32Array, p: number) => void; prog?: (p: number) => void }
  >();
  private meters: { at: number; v: Meter }[] = [];
  private ready: Promise<void> | null = null;
  private n = 0;
  private gain: GainNode | null = null;
  volume = 1;
  private lastAc = 0;
  private lastWall = 0;
  private stuck = false;
  constructor() {
    this.worker.onmessage = (e) => {
      const d = e.data;
      if (d.type === 'meter') {
        if (d.epoch === this.epoch) this.meters.push({ at: d.at, v: d });
      } else if (d.type === 'reply') {
        const c = this.calls.get(d.id);
        this.calls.delete(d.id);
        d.err ? c?.rej(new Error(d.err)) : c?.res(d.ok);
      } else if (d.type === 'chunk') this.calls.get(d.id)?.chunk?.(d.d, d.p);
      else if (d.type === 'progress') this.calls.get(d.id)?.prog?.(d.p);
    };
  }
  init() {
    return (this.ready ??= (async () => {
      this.ac = new AudioContext({ sampleRate: SR, latencyHint: 'interactive' });
      await this.ac.audioWorklet.addModule(URL.createObjectURL(new Blob([WORKLET], { type: 'text/javascript' })));
      this.node = new AudioWorkletNode(this.ac, 'rw-out', { numberOfInputs: 0, outputChannelCount: [2] });
      this.gain = this.ac.createGain();
      this.gain.gain.value = this.volume;
      this.node.connect(this.gain).connect(this.ac.destination);
      const ch = new MessageChannel();
      this.node.port.postMessage({ port: ch.port1 }, [ch.port1]);
      this.worker.postMessage({ type: 'port', port: ch.port2 }, [ch.port2]);
      this.node.port.onmessage = (e) => {
        if (e.data.epoch !== this.epoch) return;
        if (e.data.start != null) this.startAt = e.data.start;
        if (e.data.gap) this.gap += e.data.gap;
      };
    })());
  }
  setVolume(v: number) {
    this.volume = v;
    if (this.gain) this.gain.gain.value = v;
  }
  doc(project: Project, status: Record<string, MixStatus>, override?: Sequence | null) {
    this.worker.postMessage({ type: 'doc', project, status, override });
  }
  async play(t: number, rate = 1, seqId = '', grain = 0) {
    const e = ++this.epoch;
    this.t0 = t;
    this.rate = rate;
    this.startAt = -1;
    this.gap = 0;
    this.meters = [];
    this.wall = performance.now();
    this.stuck = false;
    try {
      await this.init();
      if (this.ac!.state !== 'running') await Promise.race([this.ac!.resume(), new Promise((r) => setTimeout(r, 300))]);
    } catch {
      this.stuck = true;
    }
    if (e !== this.epoch) return;
    this.wall = performance.now();
    this.lastWall = 0;
    this.node?.port.postMessage({ epoch: e });
    this.worker.postMessage({ type: 'play', t, rate, epoch: e, seqId, grain });
  }
  stop() {
    this.epoch++;
    this.node?.port.postMessage({ epoch: -1 });
    this.worker.postMessage({ type: 'stop' });
    this.meters = [];
  }
  /** Timeline seconds being heard right now. */
  time(): number {
    const now = performance.now();
    if (this.ac && !this.stuck) {
      const c = this.ac.currentTime;
      if (!this.lastWall || c !== this.lastAc) {
        this.lastAc = c;
        this.lastWall = now;
      } else if (now - this.lastWall > 700) {
        this.stuck = true;
        this.t0 += this.startAt >= 0 ? Math.max(0, c - this.startAt - this.gap) * this.rate : 0;
        this.wall = now;
      }
      if (!this.stuck) {
        if (this.rate < 0 || this.rate > 4) return this.t0 + ((now - this.wall) / 1000) * this.rate;
        if (this.startAt < 0) return this.t0;
        const lat = Math.min(0.2, this.ac.outputLatency || this.ac.baseLatency || 0);
        return (
          this.t0 + Math.max(0, c + Math.min(0.03, (now - this.lastWall) / 1000) - this.startAt - this.gap - lat) * this.rate
        );
      }
    }
    return this.t0 + ((now - this.wall) / 1000) * this.rate;
  }
  meter(): Meter | null {
    const at = ((this.time() - this.t0) / this.rate) * SR;
    let v: Meter | null = null;
    while (this.meters.length && this.meters[0].at <= at) v = this.meters.shift()!.v;
    return v;
  }
  call(
    type: string,
    args: any,
    o: { chunk?: (d: Float32Array, p: number) => void; prog?: (p: number) => void } = {},
  ): Promise<any> {
    const id = `c${++this.n}`;
    return new Promise((res, rej) => {
      this.calls.set(id, { res, rej, ...o });
      this.worker.postMessage({ type, id, ...args });
    });
  }
}
