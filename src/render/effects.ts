/** Effect and transition definitions. The inspector builds its controls from the same tables the GPU code uses. */
export interface PDef {
  k: string;
  label: string;
  type?: 'num' | 'color' | 'bool' | 'select';
  min?: number;
  max?: number;
  def: number | string | boolean;
  step?: number;
  unit?: string;
  opts?: string[];
}
export interface Pass {
  frag: string;
  dir?: [number, number];
  down?: (p: Record<string, any>, px: number) => number;
}
export interface EffectDef {
  type: string;
  name: string;
  cat: 'Blur & sharpen' | 'Keying' | 'Stylize' | 'Distort' | 'Light' | 'Generate' | 'Color';
  params: PDef[];
  passes: Pass[];
  pad?: (p: Record<string, any>) => number;
  time?: boolean;
  first?: boolean;
}
const n = (k: string, label: string, min: number, max: number, def: number, step = 1, unit = ''): PDef => ({
  k,
  label,
  type: 'num',
  min,
  max,
  def,
  step,
  unit,
});
const col = (k: string, label: string, def: string): PDef => ({ k, label, type: 'color', def });
const sel = (k: string, label: string, opts: string[], def = 0): PDef => ({ k, label, type: 'select', opts, def });
const bool = (k: string, label: string, def = false): PDef => ({ k, label, type: 'bool', def });
const ds = (s: (p: any) => number) => (p: any, px: number) => {
  const v = s(p) * px;
  return v > 48 ? 8 : v > 24 ? 4 : v > 10 ? 2 : 1;
};
const GAUSS = (sigma: string, src = 'u_tex', open = false) =>
  `vec2 st=u_dir/vec2(textureSize(${src},0)); float s=max(${sigma}*u_px/u_down,0.001); int N=int(min(ceil(s*2.6),28.)); vec4 a=vec4(0); float w=0.; for(int i=-N;i<=N;i++){ float g=exp(-.5*float(i*i)/(s*s)); a+=g*texture(${src},${open ? 'v_uv+st*float(i)' : 'clamp(v_uv+st*float(i),u_box.xy,u_box.zw)'}); w+=g; } o=a/w;`;
export const EFFECTS: EffectDef[] = [
  {
    type: 'blur',
    name: 'Gaussian blur',
    cat: 'Blur & sharpen',
    params: [n('r', 'Amount', 0, 200, 20, 0.5)],
    passes: [
      { frag: GAUSS('u_r*.5'), dir: [1, 0], down: ds((p) => p.r * 0.5) },
      { frag: GAUSS('u_r*.5'), dir: [0, 1], down: ds((p) => p.r * 0.5) },
    ],
  },
  {
    type: 'dirblur',
    name: 'Directional blur',
    cat: 'Blur & sharpen',
    params: [n('r', 'Length', 0, 300, 40), n('a', 'Angle', -180, 180, 0, 1, '°')],
    passes: [
      {
        frag: `vec2 d=vec2(cos(radians(u_a)),sin(radians(u_a)))*u_r*u_px/u_size; vec4 a=vec4(0); for(int i=0;i<32;i++) a+=texture(u_tex,clamp(v_uv+d*(float(i)/31.-.5),u_box.xy,u_box.zw)); o=a/32.;`,
      },
    ],
  },
  {
    type: 'zoomblur',
    name: 'Zoom blur',
    cat: 'Blur & sharpen',
    params: [n('r', 'Amount', 0, 100, 20), n('x', 'Center X', 0, 100, 50, 0.1, '%'), n('y', 'Center Y', 0, 100, 50, 0.1, '%')],
    passes: [
      {
        frag: `vec2 c=vec2(u_x,u_y)*.01, d=(v_uv-c)*u_r*.006; vec4 a=vec4(0); float j=hash(v_uv*u_size)*.6; for(int i=0;i<32;i++) a+=texture(u_tex,v_uv-d*(float(i)+j)/32.); o=a/32.;`,
      },
    ],
  },
  {
    type: 'sharpen',
    name: 'Sharpen',
    cat: 'Blur & sharpen',
    params: [n('amt', 'Amount', 0, 300, 60, 1, '%'), n('r', 'Radius', 0.5, 6, 1, 0.1), n('th', 'Protect noise', 0, 20, 2, 0.1)],
    passes: [
      {
        frag: `vec2 e=u_r*max(u_px,.5)/u_size; vec4 c=texture(u_tex,v_uv); vec3 b=vec3(0); for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++) b+=texture(u_tex,v_uv+vec2(x,y)*e).rgb*(x==0&&y==0?4.:(x==0||y==0)?2.:1.); b/=16.; vec3 d=c.rgb-b; float m=smoothstep(u_th*.004,u_th*.012+.0001,abs(luma(d))); o=vec4(clamp(c.rgb+d*u_amt*.02*m,0.,max(1.,c.a*4.)),c.a);`,
      },
    ],
  },
  {
    type: 'denoisev',
    name: 'Reduce grain',
    cat: 'Blur & sharpen',
    params: [n('amt', 'Amount', 0, 100, 30), n('r', 'Radius', 1, 6, 2.5, 0.1)],
    passes: [
      {
        frag: `vec4 c=texture(u_tex,v_uv),a=vec4(0); float w=0.,s=.0004+u_amt*u_amt*.0000025; vec2 e=u_r*max(u_px,.4)/u_size*.5; for(int y=-3;y<=3;y++)for(int x=-3;x<=3;x++){ vec4 q=texture(u_tex,v_uv+vec2(x,y)*e); vec3 d=q.rgb-c.rgb; float g=exp(-float(x*x+y*y)/8.-dot(d,d)/s); a+=q*g; w+=g; } o=a/w;`,
      },
    ],
  },
  {
    type: 'chroma',
    name: 'Green screen key',
    cat: 'Keying',
    first: true,
    params: [
      col('key', 'Screen color', '#00c840'),
      n('tol', 'Tolerance', 0, 100, 34, 0.5),
      n('soft', 'Edge softness', 0, 100, 16, 0.5),
      n('spill', 'Spill removal', 0, 100, 60),
      n('shrink', 'Shrink edge', 0, 10, 0.6, 0.1),
      n('clipB', 'Clean black', 0, 60, 4, 0.5),
      n('clipW', 'Clean white', 0, 60, 6, 0.5),
      sel('view', 'View', ['Result', 'Matte']),
    ],
    passes: [
      {
        frag: `vec4 c=texture(u_tex,v_uv); vec3 k=u_key; vec2 kc=vec2(dot(k,vec3(-.1146,-.3854,.5)),dot(k,vec3(.5,-.4542,-.0458))); float a=1.; vec2 e=1./u_size; 
      a=0.; for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){ vec4 q=texture(u_tex,v_uv+vec2(x,y)*e*.8); vec3 p=q.a>0.?q.rgb/q.a:q.rgb; vec2 pc=vec2(dot(p,vec3(-.1146,-.3854,.5)),dot(p,vec3(.5,-.4542,-.0458))); vec2 kd=normalize(kc+1e-5); float al=dot(pc,kd), ac=abs(pc.x*kd.y-pc.y*kd.x); float d=length(vec2(max(0.,length(kc)-al)*1.,ac*1.25))/max(length(kc),.02); float m=smoothstep(u_tol*.012,u_tol*.012+u_soft*.012+.01,d); a+=m; } a/=9.;
      o=vec4(c.a>0.?c.rgb/c.a:c.rgb,a*c.a);`,
      },
      {
        frag: `vec4 c=texture(u_tex,v_uv); float a=c.a; vec2 e=u_shrink*max(u_px,.5)/u_size; if(u_shrink>0.){ for(int i=0;i<12;i++){ float t=float(i)*.5236; a=min(a,texture(u_tex,v_uv+vec2(cos(t),sin(t))*e).a); } } a=clamp((a-u_clipB*.01)/max(.01,1.-(u_clipB+u_clipW)*.01),0.,1.);
      vec3 p=c.rgb; bool g=u_key.g>=u_key.b; float sp=u_spill*.01; if(g){ float lim=mix(p.g,min(p.g,(p.r+p.b)*.5+max(0.,max(p.r,p.b)-(p.r+p.b)*.5)*.5),sp); float dl=p.g-lim; p.g=lim; p.rb+=dl*.25; } else { float lim=mix(p.b,min(p.b,max(p.r,p.g)),sp); float dl=p.b-lim; p.b=lim; p.rg+=dl*.25; }
      o=u_view>.5?vec4(vec3(a),1.):vec4(p*a,a);`,
      },
    ],
  },
  {
    type: 'lumakey',
    name: 'Luma key',
    cat: 'Keying',
    first: true,
    params: [n('lo', 'Threshold', 0, 100, 10, 0.5), n('soft', 'Softness', 0, 100, 10, 0.5), bool('inv', 'Key out bright areas')],
    passes: [
      {
        frag: `vec4 c=texture(u_tex,v_uv); float l=luma(c.a>0.?c.rgb/c.a:c.rgb); float a=smoothstep(u_lo*.01,u_lo*.01+u_soft*.01+.001,l); if(u_inv>.5)a=1.-smoothstep(1.-u_lo*.01-u_soft*.01-.001,1.-u_lo*.01,l); o=c*a;`,
      },
    ],
  },
  {
    type: 'glow',
    name: 'Glow',
    cat: 'Light',
    params: [
      n('th', 'Threshold', 0, 100, 60),
      n('r', 'Radius', 1, 150, 40),
      n('amt', 'Intensity', 0, 300, 80, 1, '%'),
      col('tint', 'Tint', '#ffffff'),
    ],
    passes: [
      {
        frag: `vec4 c=texture(u_tex,v_uv); float l=max(c.r,max(c.g,c.b)); o=vec4(c.rgb*smoothstep(u_th*.01-.1,u_th*.01+.1,l),c.a);`,
        down: ds((p) => p.r * 0.5),
      },
      { frag: GAUSS('u_r*.5', 'u_tex', true), dir: [1, 0], down: ds((p) => p.r * 0.5) },
      { frag: GAUSS('u_r*.5', 'u_tex', true), dir: [0, 1], down: ds((p) => p.r * 0.5) },
      {
        frag: `vec4 c=texture(u_orig,v_uv),g=texture(u_tex,v_uv); vec3 b=g.rgb*u_tint*u_amt*.01; o=vec4(c.rgb+b*(1.-c.rgb*.5),max(c.a,clamp(max(b.r,max(b.g,b.b)),0.,1.)*g.a));`,
      },
    ],
    pad: (p) => p.r,
  },
  {
    type: 'shadow',
    name: 'Drop shadow',
    cat: 'Light',
    params: [
      col('color', 'Color', '#000000'),
      n('op', 'Opacity', 0, 100, 60, 1, '%'),
      n('dist', 'Distance', 0, 200, 14),
      n('ang', 'Angle', -180, 180, 90, 1, '°'),
      n('r', 'Softness', 0, 150, 24),
    ],
    passes: [
      { frag: GAUSS('u_r*.5+.01', 'u_tex', true), dir: [1, 0], down: ds((p) => p.r * 0.5) },
      { frag: GAUSS('u_r*.5+.01', 'u_tex', true), dir: [0, 1], down: ds((p) => p.r * 0.5) },
      {
        frag: `vec4 c=texture(u_orig,v_uv); vec2 d=vec2(cos(radians(u_ang)),sin(radians(u_ang)))*u_dist*u_px/u_size; float a=texture(u_tex,v_uv-d).a*u_op*.01; o=c+vec4(u_color*a,a)*(1.-c.a);`,
      },
    ],
    pad: (p) => p.r * 1.3 + p.dist,
  },
  {
    type: 'outline',
    name: 'Outline',
    cat: 'Light',
    params: [col('color', 'Color', '#ffffff'), n('w', 'Width', 0, 60, 8, 0.5)],
    passes: [
      {
        frag: `vec4 c=texture(u_tex,v_uv); float a=c.a; for(int j=1;j<=3;j++) for(int i=0;i<24;i++){ float t=float(i)*.2618; a=max(a,texture(u_tex,v_uv+vec2(cos(t),sin(t))*u_w*float(j)/3.*u_px/u_size).a); } o=c+vec4(u_color*a,a)*(1.-c.a);`,
      },
    ],
    pad: (p) => p.w + 2,
  },
  {
    type: 'vignette',
    name: 'Vignette',
    cat: 'Light',
    params: [
      n('amt', 'Amount', -100, 100, 50),
      n('size', 'Size', 0, 100, 55),
      n('soft', 'Softness', 1, 100, 60),
      n('round', 'Roundness', 0, 100, 30),
    ],
    passes: [
      {
        frag: `vec4 c=texture(u_tex,v_uv); vec2 q=(v_uv-u_box.xy)/(u_box.zw-u_box.xy)-.5; float ar=u_size.x*(u_box.z-u_box.x)/(u_size.y*(u_box.w-u_box.y)); q.x*=mix(1.,ar,u_round*.01); float d=length(q)*1.414; float v=smoothstep(u_size_*.01,u_size_*.01+u_soft*.01+.001,d); o=vec4(u_amt>0.?c.rgb*(1.-v*u_amt*.01):mix(c.rgb,vec3(c.a),v*-u_amt*.01),c.a);`.replace(
          /u_size_/g,
          'u_sizeP',
        ),
      },
    ],
  },
  {
    type: 'leak',
    name: 'Light leak',
    cat: 'Light',
    time: true,
    params: [
      col('a', 'Color 1', '#ff7a2e'),
      col('b', 'Color 2', '#ffd27a'),
      n('amt', 'Intensity', 0, 200, 70, 1, '%'),
      n('spd', 'Speed', 0, 200, 60),
    ],
    passes: [
      {
        frag: `vec4 c=texture(u_tex,v_uv); float t=u_time*u_spd*.006; float x=v_uv.x*1.3+sin(v_uv.y*2.+t)*.25; float f=pow(max(0.,sin(x*2.1+t*1.7)*.5+.5),4.)+.6*pow(max(0.,sin(x*3.7-t*1.1+2.)*.5+.5),6.); vec3 l=mix(u_a,u_b,noise(v_uv*2.+t))*f*u_amt*.008; o=vec4(1.-(1.-min(c.rgb,1.))*(1.-l*c.a),c.a);`,
      },
    ],
  },
  {
    type: 'grain',
    name: 'Film grain',
    cat: 'Stylize',
    time: true,
    params: [n('amt', 'Amount', 0, 100, 22), n('sz', 'Size', 0.5, 6, 1.4, 0.1), bool('color', 'Color grain')],
    passes: [
      {
        frag: `vec4 c=texture(u_tex,v_uv); vec2 q=v_uv*u_size/(u_sz*max(u_px,.35)); float s=floor(u_time*24.); vec3 g=vec3(noise(q+s*17.3),noise(q*1.01+s*31.7+50.),noise(q*.99+s*11.1+99.))-.5; if(u_color<.5)g=g.rrr; float l=luma(c.rgb); o=vec4(c.rgb+g*u_amt*.006*c.a*(1.-.6*l)*smoothstep(-.05,.2,l),c.a);`,
      },
    ],
  },
  {
    type: 'vhs',
    name: 'VHS tape',
    cat: 'Stylize',
    time: true,
    params: [n('amt', 'Amount', 0, 100, 60), n('bleed', 'Color bleed', 0, 100, 50), n('noiseAmt', 'Noise', 0, 100, 35)],
    passes: [
      {
        frag: `float a=u_amt*.01,t=floor(u_time*30.); float y=v_uv.y; float w=(noise(vec2(y*90.,t))-.5)*.004*a+smoothstep(.985,1.,sin(y*3.+u_time*1.3))*.03*a*(noise(vec2(y*300.,t))-.5); vec2 u=v_uv+vec2(w,0.); float b=u_bleed*.00008; vec4 c=texture(u_tex,u); vec3 s=vec3(0); for(int i=0;i<8;i++) s+=texture(u_tex,u+vec2(float(i)*b*1.6,0.)).rgb; s/=8.; float l=luma(c.rgb); vec3 r=vec3(l)+(s-luma(s)); r*=1.-.16*a*step(.5,fract(v_uv.y*270.)); r+=(noise(vec2(v_uv.x*600.,v_uv.y*480.)+t*7.)-.5)*u_noiseAmt*.004; r=mix(c.rgb,r*vec3(1.03,.99,1.04)+.02*a,min(1.,a*1.6)); o=vec4(r*c.a,c.a);`,
      },
    ],
  },
  {
    type: 'glitch',
    name: 'Digital glitch',
    cat: 'Stylize',
    time: true,
    params: [n('amt', 'Amount', 0, 100, 40), n('spd', 'Speed', 1, 30, 12), n('blk', 'Block size', 2, 100, 24)],
    passes: [
      {
        frag: `float t=floor(u_time*u_spd),a=u_amt*.01; vec2 b=floor(v_uv*vec2(u_blk*.35,u_blk)); float r=hash(b+t*1.37),h=hash(vec2(b.y,t)); vec2 d=vec2(0.); if(h<a*.55) d.x=(hash(vec2(b.y*3.1,t+4.))-.5)*.22*a; if(r<a*.12) d+=(vec2(hash(b+t),hash(b-t))-.5)*.25*a; float s=(hash(vec2(t,2.))-.5)*.03*a; vec4 c=texture(u_tex,v_uv+d); o=vec4(texture(u_tex,v_uv+d+vec2(s,0)).r,c.g,texture(u_tex,v_uv+d-vec2(s,0)).b,c.a);`,
      },
    ],
  },
  {
    type: 'rgb',
    name: 'RGB split',
    cat: 'Stylize',
    params: [n('r', 'Offset', 0, 100, 8, 0.5), n('a', 'Angle', -180, 180, 0, 1, '°')],
    passes: [
      {
        frag: `vec2 d=vec2(cos(radians(u_a)),sin(radians(u_a)))*u_r*u_px/u_size; vec4 c=texture(u_tex,v_uv),x=texture(u_tex,v_uv+d),y=texture(u_tex,v_uv-d); o=vec4(x.r,c.g,y.b,max(c.a,max(x.a,y.a)));`,
      },
    ],
  },
  {
    type: 'pixel',
    name: 'Mosaic',
    cat: 'Stylize',
    params: [n('s', 'Block size', 1, 200, 24)],
    passes: [
      {
        frag: `vec2 b=max(vec2(1.),vec2(u_s*u_px))/u_size; vec2 q=(floor(v_uv/b)+.5)*b; vec4 a=vec4(0); for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++) a+=texture(u_tex,clamp(q+vec2(x,y)*b*.3,u_box.xy,u_box.zw)); o=a/9.;`,
      },
    ],
  },
  {
    type: 'scan',
    name: 'Scan lines',
    cat: 'Stylize',
    params: [n('n', 'Lines', 20, 1000, 270), n('amt', 'Strength', 0, 100, 40)],
    passes: [{ frag: `vec4 c=texture(u_tex,v_uv); o=vec4(c.rgb*(1.-u_amt*.01*(.5+.5*cos(v_uv.y*u_n*6.2832))),c.a);` }],
  },
  {
    type: 'halftone',
    name: 'Halftone',
    cat: 'Stylize',
    params: [n('s', 'Dot size', 2, 60, 10), n('a', 'Angle', 0, 90, 30, 1, '°'), n('mix', 'Mix', 0, 100, 100, 1, '%')],
    passes: [
      {
        frag: `vec4 c=texture(u_tex,v_uv); float A=radians(u_a); mat2 m=mat2(cos(A),-sin(A),sin(A),cos(A)); vec2 q=m*(v_uv*u_size)/(u_s*u_px); vec2 g=fract(q)-.5; float l=luma(c.rgb); float d=smoothstep(.06,-.06,length(g)-sqrt(1.-l)*.72); o=vec4(mix(c.rgb,mix(c.rgb*.4+.6*c.a,c.rgb*.15,d),u_mix*.01),c.a);`,
      },
    ],
  },
  {
    type: 'posterize',
    name: 'Posterize',
    cat: 'Stylize',
    params: [n('n', 'Levels', 2, 32, 6)],
    passes: [{ frag: `vec4 c=texture(u_tex,v_uv); vec3 p=c.a>0.?c.rgb/c.a:c.rgb; o=vec4(floor(p*u_n+.5)/u_n*c.a,c.a);` }],
  },
  {
    type: 'edges',
    name: 'Edge sketch',
    cat: 'Stylize',
    params: [n('amt', 'Strength', 0, 400, 150), bool('inv', 'Light background'), n('mix', 'Mix', 0, 100, 100, 1, '%')],
    passes: [
      {
        frag: `vec2 e=max(1.,u_px)/u_size; float g[9]; int i=0; for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++)g[i++]=luma(texture(u_tex,v_uv+vec2(x,y)*e).rgb); float gx=g[2]+2.*g[5]+g[8]-g[0]-2.*g[3]-g[6],gy=g[6]+2.*g[7]+g[8]-g[0]-2.*g[1]-g[2]; float s=clamp(length(vec2(gx,gy))*u_amt*.01,0.,1.); if(u_inv>.5)s=1.-s; vec4 c=texture(u_tex,v_uv); o=vec4(mix(c.rgb,vec3(s)*c.a,u_mix*.01),c.a);`,
      },
    ],
  },
  {
    type: 'corner',
    name: 'Corner pin',
    cat: 'Distort',
    params: [
      n('x0', 'Top left X', -100, 100, 0, 0.1, '%'),
      n('y0', 'Top left Y', -100, 100, 0, 0.1, '%'),
      n('x1', 'Top right X', -100, 100, 0, 0.1, '%'),
      n('y1', 'Top right Y', -100, 100, 0, 0.1, '%'),
      n('x2', 'Bottom right X', -100, 100, 0, 0.1, '%'),
      n('y2', 'Bottom right Y', -100, 100, 0, 0.1, '%'),
      n('x3', 'Bottom left X', -100, 100, 0, 0.1, '%'),
      n('y3', 'Bottom left Y', -100, 100, 0, 0.1, '%'),
    ],
    passes: [
      {
        frag: `vec2 a=vec2(u_x0,u_y0)*.01,b=vec2(1.+u_x1*.01,u_y1*.01),c=vec2(1.+u_x2*.01,1.+u_y2*.01),d=vec2(u_x3*.01,1.+u_y3*.01); vec2 s=a-b+c-d; float g=0.,h=0.; vec2 d1=b-c,d2=d-c; float D=d1.x*d2.y-d1.y*d2.x; g=(s.x*d2.y-s.y*d2.x)/D; h=(d1.x*s.y-d1.y*s.x)/D; mat3 M=mat3(b.x-a.x+g*b.x,b.y-a.y+g*b.y,g, d.x-a.x+h*d.x,d.y-a.y+h*d.y,h, a.x,a.y,1.); vec3 q=inverse(M)*vec3((v_uv-u_box.xy)/(u_box.zw-u_box.xy),1.); vec2 u=q.xy/q.z; vec2 f=fwidth(u); vec2 k=smoothstep(vec2(0),f,u)*smoothstep(vec2(0),f,1.-u); o=texture(u_tex,mix(u_box.xy,u_box.zw,u))*k.x*k.y*step(0.,q.z);`,
      },
    ],
    pad: (p) => Math.max(...['x0', 'y0', 'x1', 'y1', 'x2', 'y2', 'x3', 'y3'].map((k) => Math.abs(p[k]))) * 10.8,
  },
  {
    type: 'lens',
    name: 'Lens distortion',
    cat: 'Distort',
    params: [n('k', 'Curvature', -100, 100, 20), n('z', 'Zoom', 50, 200, 100, 1, '%'), n('ca', 'Color fringing', 0, 100, 0)],
    passes: [
      {
        frag: `vec2 q=(v_uv-.5)*100./u_z; float ar=u_size.x/u_size.y; vec2 p=q*vec2(ar,1.); float r=dot(p,p); vec4 c; float k=u_k*.01,f=u_ca*.0006; vec2 a=.5+q*(1.+k*r)*(1.+f*r*4.),b=.5+q*(1.+k*r),d=.5+q*(1.+k*r)*(1.-f*r*4.); vec2 m=step(vec2(0),b)*step(b,vec2(1)); c=texture(u_tex,b); o=vec4(texture(u_tex,a).r,c.g,texture(u_tex,d).b,c.a)*m.x*m.y;`,
      },
    ],
  },
  {
    type: 'wave',
    name: 'Wave',
    cat: 'Distort',
    time: true,
    params: [n('a', 'Height', 0, 100, 12), n('w', 'Wavelength', 10, 1000, 220), n('s', 'Speed', -300, 300, 60)],
    passes: [
      {
        frag: `float p=v_uv.x*u_size.x/(u_w*u_px)*6.2832+u_time*u_s*.06; o=texture(u_tex,v_uv+vec2(0.,sin(p)*u_a*u_px/u_size.y));`,
      },
    ],
    pad: (p) => p.a,
  },
  {
    type: 'shake',
    name: 'Camera shake',
    cat: 'Distort',
    time: true,
    params: [
      n('a', 'Amount', 0, 100, 14),
      n('f', 'Speed', 0.2, 20, 4, 0.1),
      n('rot', 'Rotation', 0, 10, 0.8, 0.1, '°'),
      n('z', 'Zoom to hide edges', 100, 130, 105, 0.5, '%'),
    ],
    passes: [
      {
        frag: `float t=u_time*u_f; vec2 d=(vec2(noise(vec2(t,1.3))+.5*noise(vec2(t*2.3,8.)),noise(vec2(t,7.7))+.5*noise(vec2(t*2.1,3.)))-.75)*u_a*2.*u_px/u_size; float r=radians((noise(vec2(t*.8,13.))-.5)*2.*u_rot); vec2 q=(v_uv-.5)*u_size*100./u_z; q=mat2(cos(r),-sin(r),sin(r),cos(r))*q; o=texture(u_tex,q/u_size+.5+d);`,
      },
    ],
  },
  {
    type: 'mirror',
    name: 'Mirror',
    cat: 'Distort',
    params: [sel('m', 'Mode', ['Left to right', 'Right to left', 'Top to bottom', 'Bottom to top', 'Kaleidoscope'])],
    passes: [
      {
        frag: `vec2 u=v_uv; if(u_m<.5)u.x=u.x>.5?1.-u.x:u.x; else if(u_m<1.5)u.x=u.x<.5?1.-u.x:u.x; else if(u_m<2.5)u.y=u.y>.5?1.-u.y:u.y; else if(u_m<3.5)u.y=u.y<.5?1.-u.y:u.y; else { vec2 p=(u-.5)*vec2(u_size.x/u_size.y,1.); float a=atan(p.y,p.x),r=length(p); a=abs(mod(a,1.0472)-.5236); u=.5+vec2(cos(a),sin(a))*r*vec2(u_size.y/u_size.x,1.); u=1.-abs(1.-mod(u,2.)); } o=texture(u_tex,u);`,
      },
    ],
  },
  {
    type: 'duotone',
    name: 'Duotone',
    cat: 'Color',
    params: [col('a', 'Shadows', '#1b2a49'), col('b', 'Highlights', '#ffd9a0'), n('mix', 'Mix', 0, 100, 100, 1, '%')],
    passes: [
      {
        frag: `vec4 c=texture(u_tex,v_uv); vec3 p=c.a>0.?c.rgb/c.a:c.rgb; o=vec4(mix(p,mix(u_a,u_b,clamp(luma(p),0.,1.)),u_mix*.01)*c.a,c.a);`,
      },
    ],
  },
  {
    type: 'bw',
    name: 'Black and white',
    cat: 'Color',
    params: [n('r', 'Reds', -100, 200, 40), n('g', 'Greens', -100, 200, 50), n('b', 'Blues', -100, 200, 10)],
    passes: [{ frag: `vec4 c=texture(u_tex,v_uv); o=vec4(vec3(dot(c.rgb,vec3(u_r,u_g,u_b)*.01)),c.a);` }],
  },
  {
    type: 'invert',
    name: 'Invert',
    cat: 'Color',
    params: [n('mix', 'Mix', 0, 100, 100, 1, '%')],
    passes: [{ frag: `vec4 c=texture(u_tex,v_uv); o=vec4(mix(c.rgb,c.a-c.rgb,u_mix*.01),c.a);` }],
  },
  {
    type: 'gradmap',
    name: 'Color wash',
    cat: 'Generate',
    params: [col('a', 'Top', '#ff6a3d'), col('b', 'Bottom', '#3d5bff'), n('op', 'Opacity', 0, 100, 40, 1, '%')],
    passes: [
      {
        frag: `vec4 c=texture(u_tex,v_uv); vec3 g=mix(u_a,u_b,v_uv.y); vec3 p=c.a>0.?c.rgb/c.a:c.rgb; vec3 s=mix(2.*p*g,1.-2.*(1.-p)*(1.-g),step(.5,p)); o=vec4(mix(p,s,u_op*.01)*c.a,c.a);`,
      },
    ],
  },
  {
    type: 'letterbox',
    name: 'Letterbox bars',
    cat: 'Generate',
    params: [n('r', 'Aspect ratio', 1, 3, 2.39, 0.01, ':1'), col('color', 'Color', '#000000')],
    passes: [
      {
        frag: `vec4 c=texture(u_tex,v_uv); float ar=u_size.x/u_size.y; float b=ar<u_r?step(ar/u_r,abs(v_uv.y-.5)*2.):step(u_r/ar,abs(v_uv.x-.5)*2.); o=mix(c,vec4(u_color,1.),b);`,
      },
    ],
  },
  {
    type: 'border',
    name: 'Border',
    cat: 'Generate',
    params: [n('w', 'Width', 0, 200, 16), col('color', 'Color', '#ffffff')],
    passes: [
      {
        frag: `vec4 c=texture(u_tex,v_uv); vec2 q=(v_uv-u_box.xy)*u_size,e=(u_box.zw-v_uv)*u_size; float d=min(min(q.x,q.y),min(e.x,e.y)); float b=(1.-smoothstep(u_w*u_px-.5,u_w*u_px+.5,d))*step(0.,d); o=mix(c,vec4(u_color,1.),b);`,
      },
    ],
  },
  {
    type: 'bars',
    name: 'Background blur fill',
    cat: 'Generate',
    params: [n('r', 'Blur', 5, 200, 70), n('z', 'Zoom', 100, 400, 140, 1, '%'), n('dim', 'Dim', 0, 100, 25, 1, '%')],
    passes: [],
  },
];
export const EFFECT: Record<string, EffectDef> = Object.fromEntries(EFFECTS.map((e) => [e.type, e]));

export interface TransDef {
  type: string;
  name: string;
  cat: string;
  frag: string;
  params?: PDef[];
}
const DIR = sel('dir', 'Direction', ['Left', 'Right', 'Up', 'Down']);
const D = `vec2 d=u_dir<.5?vec2(1,0):u_dir<1.5?vec2(-1,0):u_dir<2.5?vec2(0,1):vec2(0,-1);`;
export const TRANSITIONS: TransDef[] = [
  { type: 'dissolve', name: 'Cross dissolve', cat: 'Dissolve', frag: `o=mix(A(v_uv),B(v_uv),u_p);` },
  {
    type: 'dipblack',
    name: 'Dip to color',
    cat: 'Dissolve',
    params: [col('color', 'Color', '#000000')],
    frag: `vec4 k=vec4(u_color,1.); o=u_p<.5?mix(A(v_uv),k,smoothstep(0.,1.,u_p*2.)):mix(k,B(v_uv),smoothstep(0.,1.,u_p*2.-1.));`,
  },
  {
    type: 'flash',
    name: 'Flash',
    cat: 'Dissolve',
    frag: `vec4 c=mix(A(v_uv),B(v_uv),smoothstep(.4,.6,u_p)); float f=pow(1.-abs(u_p*2.-1.),2.)*1.4; o=vec4(c.rgb+f*max(c.a,f*.7),max(c.a,min(1.,f)));`,
  },
  {
    type: 'lumafade',
    name: 'Luma fade',
    cat: 'Dissolve',
    frag: `vec4 a=A(v_uv),b=B(v_uv); float l=luma(a.rgb); o=mix(a,b,smoothstep(l-.25,l+.25,u_p*1.5-.25));`,
  },
  {
    type: 'blurfade',
    name: 'Blur dissolve',
    cat: 'Dissolve',
    frag: `float r=(1.-abs(u_p*2.-1.))*.035; vec4 a=vec4(0),b=vec4(0); for(int i=0;i<24;i++){ float t=float(i)*2.39996,q=sqrt(float(i)/24.)*r; vec2 e=vec2(cos(t),sin(t)*u_ratio)*q; a+=A(v_uv+e); b+=B(v_uv+e); } o=mix(a,b,smoothstep(.2,.8,u_p))/24.;`,
  },
  {
    type: 'wipe',
    name: 'Wipe',
    cat: 'Wipe',
    params: [DIR, n('soft', 'Feather', 0, 100, 4)],
    frag: `${D} float x=dot(v_uv-.5,d)+.5,s=u_soft*.005+.0005,e=1.-u_p*(1.+s); o=mix(A(v_uv),B(v_uv),smoothstep(e,e+s,x));`,
  },
  {
    type: 'iris',
    name: 'Iris',
    cat: 'Wipe',
    params: [n('soft', 'Feather', 0, 100, 4), bool('close', 'Close inward')],
    frag: `float r=length((v_uv-.5)*vec2(u_ratio,1.))/length(vec2(u_ratio,1.)*.5),s=u_soft*.005+.002,p=u_close>.5?1.-u_p:u_p; float m=smoothstep(p*(1.+s)-s,p*(1.+s),r); if(u_close>.5)m=1.-m; o=mix(B(v_uv),A(v_uv),m);`,
  },
  {
    type: 'clock',
    name: 'Clock wipe',
    cat: 'Wipe',
    params: [n('soft', 'Feather', 0, 100, 2)],
    frag: `vec2 q=(v_uv-.5)*vec2(u_ratio,1.); float a=atan(q.x,-q.y)/6.28318; a=a<0.?a+1.:a; float s=u_soft*.002+.001; o=mix(B(v_uv),A(v_uv),smoothstep(u_p*(1.+s)-s,u_p*(1.+s),a));`,
  },
  {
    type: 'blinds',
    name: 'Blinds',
    cat: 'Wipe',
    params: [n('n', 'Slats', 2, 40, 10)],
    frag: `float x=fract(v_uv.x*u_n); o=x<u_p?B(v_uv):A(v_uv);`,
  },
  {
    type: 'push',
    name: 'Push',
    cat: 'Slide',
    params: [DIR],
    frag: `${D} float e=ease(u_p); vec2 a=v_uv+d*e,b=v_uv+d*(e-1.); vec2 k=step(vec2(0),a)*step(a,vec2(1)); o=k.x*k.y>.5?A(a):B(b);`,
  },
  {
    type: 'slide',
    name: 'Slide over',
    cat: 'Slide',
    params: [DIR],
    frag: `${D} float e=ease(u_p); vec2 b=v_uv+d*(e-1.); vec2 k=step(vec2(0),b)*step(b,vec2(1)); vec4 a=A(v_uv+d*e*.25); a.rgb*=1.-.4*e; o=k.x*k.y>.5?over(B(b),a):a;`,
  },
  {
    type: 'whip',
    name: 'Whip pan',
    cat: 'Slide',
    params: [DIR],
    frag: `${D} float e=ease(u_p),v=sin(u_p*3.14159)*.32; vec4 c=vec4(0); for(int i=0;i<24;i++){ vec2 q=v_uv+d*(e+(float(i)/23.-.5)*v); vec2 f=fract(q); bool b=dot(floor(q),d)>.5; c+=b?B(f):A(f);} o=c/24.;`,
  },
  {
    type: 'zoom',
    name: 'Zoom through',
    cat: 'Zoom',
    frag: `float e=ease(u_p); vec4 a=vec4(0),b=vec4(0); float v=sin(u_p*3.14159)*.22; for(int i=0;i<16;i++){ float s=(float(i)/15.-.5)*v; a+=A(.5+(v_uv-.5)/(1.+e*1.8+s)); b+=B(.5+(v_uv-.5)/(.45+.55*e+s*.4)); } o=mix(a,b,smoothstep(.35,.65,u_p))/16.;`,
  },
  {
    type: 'zoomout',
    name: 'Zoom out',
    cat: 'Zoom',
    frag: `float e=ease(u_p); float s=1.-e*.7; vec2 q=.5+(v_uv-.5)/s; vec2 k=step(vec2(0),q)*step(q,vec2(1)); vec4 b=B(.5+(v_uv-.5)/(1.25-.25*e)); o=k.x*k.y>.5?over(A(q)*(1.-smoothstep(.6,1.,u_p)),b):b;`,
  },
  {
    type: 'spin',
    name: 'Spin',
    cat: 'Zoom',
    frag: `float e=ease(u_p),v=sin(u_p*3.14159); vec4 c=vec4(0); vec2 q=(v_uv-.5)*vec2(u_ratio,1.); for(int i=0;i<20;i++){ float t=(e+(float(i)/19.-.5)*v*.12); float a=(u_p<.5?t:t-1.)*3.14159; vec2 r=mat2(cos(a),-sin(a),sin(a),cos(a))*q/(1.+v*.8)/vec2(u_ratio,1.)+.5; r=1.-abs(1.-mod(r,2.)); c+=u_p<.5?A(r):B(r);} o=c/20.;`,
  },
  {
    type: 'glitcht',
    name: 'Glitch cut',
    cat: 'Stylized',
    frag: `float v=1.-abs(u_p*2.-1.),t=floor(u_p*14.); vec2 b=floor(v_uv*vec2(8.,24.)); float h=hash(vec2(b.y,t)); vec2 d=vec2(h<v*.7?(hash(vec2(b.y,t+3.))-.5)*.3*v:0.,0.); bool k=hash(b+t)*.5+.25<u_p; float s=.02*v; vec4 x=k?B(v_uv+d):A(v_uv+d); o=vec4(k?B(v_uv+d+vec2(s,0)).r:A(v_uv+d+vec2(s,0)).r,x.g,k?B(v_uv+d-vec2(s,0)).b:A(v_uv+d-vec2(s,0)).b,x.a);`,
  },
  {
    type: 'burn',
    name: 'Film burn',
    cat: 'Stylized',
    frag: `float nz=noise(v_uv*vec2(3.,2.)+u_p*2.)*.6+noise(v_uv*7.)*.25; float m=smoothstep(0.,.25,u_p*1.5-nz-v_uv.x*.2); float e=smoothstep(.0,.5,m)*(1.-smoothstep(.5,1.,m)); vec4 c=mix(A(v_uv),B(v_uv),m); float v=1.-abs(u_p*2.-1.); o=vec4(c.rgb+(vec3(1.,.45,.12)*e*1.6+vec3(1.,.7,.3)*v*v*.5)*max(c.a,.6*e),max(c.a,e*v));`,
  },
  {
    type: 'pixelt',
    name: 'Pixelate',
    cat: 'Stylized',
    frag: `float v=1.-abs(u_p*2.-1.); vec2 b=vec2(1.,u_ratio)*max(.0005,v*v*.09); vec2 q=v<.03?v_uv:(floor(v_uv/b)+.5)*b; o=mix(A(q),B(q),smoothstep(.45,.55,u_p));`,
  },
  {
    type: 'ripple',
    name: 'Ripple',
    cat: 'Stylized',
    frag: `vec2 q=v_uv-.5; float r=length(q*vec2(u_ratio,1.)),v=1.-abs(u_p*2.-1.); vec2 e=q/max(r,.001)*sin(r*40.-u_p*18.)*.03*v; o=mix(A(v_uv+e),B(v_uv+e),smoothstep(.3,.7,u_p));`,
  },
  {
    type: 'inkmask',
    name: 'Ink bleed',
    cat: 'Stylized',
    frag: `float nz=noise(v_uv*vec2(u_ratio,1.)*4.)*.5+noise(v_uv*vec2(u_ratio,1.)*9.)*.3+noise(v_uv*vec2(u_ratio,1.)*21.)*.2; o=mix(A(v_uv),B(v_uv),smoothstep(-.03,.03,u_p*1.1-.05-nz*.9));`,
  },
];
export const TRANSITION: Record<string, TransDef> = Object.fromEntries(TRANSITIONS.map((t) => [t.type, t]));
export const AUDIO_TRANSITIONS = [
  { type: 'xfade', name: 'Constant power' },
  { type: 'xgain', name: 'Constant gain' },
];
