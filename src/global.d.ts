interface RW {
  call(ch: string, ...a: any[]): Promise<any>;
  on(ch: string, fn: (d: any) => void): void;
  exportEvent(d: any): void;
  pathOf(f: File): string;
}
interface Window {
  rw: RW;
  __rw?: any;
}
declare module '*.css';
declare module '*?worker' {
  const W: new () => Worker;
  export default W;
}
declare module '*?worker&url' {
  const u: string;
  export default u;
}
declare module '*?url' {
  const u: string;
  export default u;
}
