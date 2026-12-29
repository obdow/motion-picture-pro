export const VERT = `#version 300 es
out vec2 v_uv; void main(){ vec2 p=vec2(float((gl_VertexID<<1)&2),float(gl_VertexID&2)); v_uv=p; gl_Position=vec4(p*2.-1.,0.,1.); }`;
export const HEAD = `#version 300 es
precision highp float; precision highp int; precision highp sampler3D; precision highp usampler2D;
in vec2 v_uv; out vec4 o;
float luma(vec3 c){return dot(c,vec3(.2126,.7152,.0722));}
float hash(vec2 p){ vec3 q=fract(vec3(p.xyx)*.1031); q+=dot(q,q.yzx+33.33); return fract((q.x+q.y)*q.z); }
float noise(vec2 p){ vec2 i=floor(p),f=fract(p); f=f*f*(3.-2.*f); return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x),f.y); }
`;
/** Shared HDR math. The HDR working space is Rec. 2020 with the HLG curve, for a 1000-nit display and 203-nit white. */
export const HDRLIB = `
float hlg(float x){ return x<=.5?x*x/3.:(exp((x-.55991073)/.17883277)+.28466892)/12.; }
float hlgO(float e){ e=max(e,0.); return e<=1./12.?sqrt(3.*e):.17883277*log(12.*e-.28466892)+.55991073; }
float pq(float x){ float p=pow(max(x,0.),1./78.84375); return pow(max(p-.8359375,0.)/(18.8515625-18.6875*p),1./.1593017578125); }
float pqO(float y){ float p=pow(clamp(y,0.,1.),.1593017578125); return pow((.8359375+18.8515625*p)/(1.+18.6875*p),78.84375); }
vec3 hlg3(vec3 c){return vec3(hlg(c.r),hlg(c.g),hlg(c.b));} vec3 hlgO3(vec3 c){return vec3(hlgO(c.r),hlgO(c.g),hlgO(c.b));}
const mat3 M27=mat3(1.660491,-.124550,-.018151,-.587641,1.132900,-.100579,-.072850,-.008349,1.118730); const mat3 M72=mat3(.627404,.069097,.016391,.329283,.919540,.088013,.043313,.011362,.895595);
const vec3 Y20=vec3(.2627,.678,.0593);
vec3 knee(vec3 c){ float m=max(c.r,max(c.g,c.b)); const float k=.6; if(m<=k) return max(c,0.); float t=k+(1.-k)*(1.-exp(-(m-k)/(1.-k))); vec3 r=c*(t/m); float w=clamp((m-1.)/6.,0.,.7); return max(mix(r,vec3(t),w),0.); }
vec3 hlgLight(vec3 c){ vec3 e=hlg3(clamp(c,0.,1.)); return e*pow(max(dot(e,Y20),1e-5),.2); }
vec3 lightHlg(vec3 l){ return hlgO3(l*pow(max(dot(l,Y20),1e-6),-1./6.)); }
vec3 hlg2sdr(vec3 c){ return pow(knee(M27*(hlgLight(c)*1000./203.)),vec3(1./2.2)); }
vec3 sdr2hlg(vec3 c){ return lightHlg(max(M72*pow(max(c,0.),vec3(2.2)),0.)*.203); }
`;
/** Video planes (8 to 16 bit) to R'G'B' */
export const YUV =
  HEAD +
  `
uniform usampler2D u_y,u_u,u_v,u_al; uniform vec2 u_sub; uniform float u_max; uniform int u_range; uniform int u_hasA; uniform vec2 u_k;
float cs(usampler2D t, vec2 p){ ivec2 s=textureSize(t,0)-1; vec2 q=p-.5; ivec2 i=ivec2(floor(q)); vec2 f=q-vec2(i); 
 float a=float(texelFetch(t,clamp(i,ivec2(0),s),0).r),b=float(texelFetch(t,clamp(i+ivec2(1,0),ivec2(0),s),0).r),c=float(texelFetch(t,clamp(i+ivec2(0,1),ivec2(0),s),0).r),d=float(texelFetch(t,clamp(i+ivec2(1,1),ivec2(0),s),0).r); return mix(mix(a,b,f.x),mix(c,d,f.x),f.y); }
void main(){ ivec2 p=ivec2(gl_FragCoord.xy); float y=float(texelFetch(u_y,p,0).r); vec2 c=vec2(p)+.5; vec2 cp=vec2(u_sub.x>1.?(c.x-.5)/2.+.5:c.x,c.y/u_sub.y); float u=cs(u_u,cp),v=cs(u_v,cp);
 float k=(u_max+1.)/256.; if(u_range==0){ y=(y-16.*k)/(219.*k); u=(u-128.*k)/(224.*k); v=(v-128.*k)/(224.*k); } else { y/=u_max; u=(u-128.*k)/u_max; v=(v-128.*k)/u_max; }
 float kr=u_k.x,kb=u_k.y,kg=1.-kr-kb; vec3 r=vec3(y+2.*(1.-kr)*v, y-2.*kb*(1.-kb)/kg*u-2.*kr*(1.-kr)/kg*v, y+2.*(1.-kb)*u); float a=u_hasA==1?float(texelFetch(u_al,p,0).r)/u_max:1.; o=vec4(r*a,a); }`;
/** Place source pixels in clip space with crop, rounded corners, camera transform. */
export const SOURCE =
  HEAD +
  HDRLIB +
  `
uniform sampler2D u_tex; uniform mat3 u_uv; uniform vec4 u_box; uniform vec4 u_crop; uniform float u_radius; uniform vec2 u_size; uniform float u_lod; uniform int u_xf; uniform mat3 u_gm; uniform int u_tvcode; uniform int u_lutN; uniform sampler3D u_lut; uniform vec3 u_dmin,u_dmax; uniform float u_blend; uniform sampler2D u_tex2; uniform vec2 u_flip; uniform int u_hdr; uniform sampler2D u_fill,u_hole; uniform int u_hasFill;
float holeAt(vec2 q){ vec2 t=1.2/vec2(textureSize(u_hole,0)); float s=0.; for(int y=-1;y<=1;y++) for(int x=-1;x<=1;x++) s+=texture(u_hole,q+vec2(x,y)*t).r; return smoothstep(.15,.85,s/9.); }
float p10(float x){return pow(10.,x);} 
float inv(float x){
 if(u_xf==3) return x>=171.2102946929/1023.?p10((x*1023.-420.)/261.5)*.19-.01:(x*1023.-95.)*.01125/(171.2102946929-95.);
 if(u_xf==4) return x<.181?(x-.125)/5.6:p10((x-.598206)/.241514)-.00873;
 if(u_xf==5) return x>5.367655*.010591+.092809?(p10((x-.385537)/.247190)-.052272)/5.555556:(x-.092809)/5.367655;
 if(u_xf==6) return .9*(x<.097465473?-(p10((.12783901-x)/.36726845)-1.)/14.98325:x<=.15277891?(x-.12512219)/1.9754798:(p10((x-.12240537)/.36726845)-1.)/14.98325);
 if(u_xf==7){ float pt=47.28711236*pow(.01+.05641088,2.); return x>=pt?exp2((x-.69336945)/.08550479)-.00964052:x>0.?sqrt(x/47.28711236)-.05641088:-.05641088; }
 if(u_xf==8) return x<=.14?(x-.0929)/6.025:(p10(3.89616*x-2.27752)-.0108)/.9892;
 if(u_xf==9) return x>=.100537775?(p10((x-.790453)/.344676)-.009468)/.555556:(x-.092864)/8.735631;
 return x; }
vec3 xform(vec3 c){ if(u_xf==0) return c; if(u_xf>=3){ if(u_tvcode==1) c=(c*876.+64.)/1023.; vec3 l=u_gm*vec3(inv(c.r),inv(c.g),inv(c.b)); l=knee(l); return mix(4.5*l,1.099*pow(l,vec3(.45))-.099,step(.018,l)); }
 vec3 l; if(u_xf==1){ c=clamp(c,0.,1.); l=vec3(hlg(c.r),hlg(c.g),hlg(c.b)); float y=dot(l,vec3(.2627,.678,.0593)); l=l*pow(max(y,1e-5),.2)*1000./203.; } else l=vec3(pq(c.r),pq(c.g),pq(c.b))*10000./203.; return pow(knee(u_gm*l),vec3(1./2.2)); }
/** Same inputs, but kept as HDR instead of being fitted to standard range. */
vec3 xformH(vec3 c){ if(u_xf==0) return sdr2hlg(c); if(u_xf==1) return c; if(u_xf==2){ vec3 l=vec3(pq(c.r),pq(c.g),pq(c.b))*10.; float m=max(l.r,max(l.g,l.b)); if(m>.8) l*=(.8+.2*(1.-exp(-(m-.8)/.2)))/m; return lightHlg(l); }
 if(u_tvcode==1) c=(c*876.+64.)/1023.; vec3 l=max(u_gm*vec3(inv(c.r),inv(c.g),inv(c.b)),0.)*.265; float m=max(l.r,max(l.g,l.b)); if(m>.7) l*=(.7+.3*(1.-exp(-(m-.7)/.3)))/m; return hlgO3(l); }
vec3 lut(vec3 c){ vec3 q=clamp((c-u_dmin)/(u_dmax-u_dmin),0.,1.); float n=float(u_lutN); return texture(u_lut,q*(n-1.)/n+.5/n).rgb; }
vec4 S(sampler2D t, vec2 q){ return textureLod(t,(u_uv*vec3(q,1.)).xy,u_lod); }
void main(){ vec2 q=(v_uv-u_box.xy)/(u_box.zw-u_box.xy); vec2 s=u_size*(u_box.zw-u_box.xy); vec2 a=vec2(u_crop.x,u_crop.y)*s,b=vec2(1.-u_crop.z,1.-u_crop.w)*s,p=q*s; vec2 h=max((b-a)*.5,0.),m=(a+b)*.5; float r=min(u_radius,min(h.x,h.y)); vec2 d=abs(p-m)-h+r; float sd=length(max(d,0.))+min(max(d.x,d.y),0.)-r; 
 bool full=u_crop==vec4(0)&&u_radius==0.; float cov=full?(all(greaterThan(q,vec2(0)))&&all(lessThan(q,vec2(1)))?1.:0.):clamp(.5-sd,0.,1.); if(cov<=0.){ o=vec4(0); return; }
 vec2 f=mix(q,1.-q,u_flip); vec4 c=S(u_tex,f); if(u_blend>0.) c=mix(c,S(u_tex2,f),u_blend); if(u_hasFill==1) c=mix(c,vec4(texture(u_fill,f).rgb,1.),holeAt(f)); if(u_xf!=0||u_lutN>0||u_hdr==1){ vec3 k=c.a>0.?c.rgb/c.a:c.rgb; if(u_hdr==1&&u_lutN==0) k=xformH(k); else { k=xform(k); if(u_lutN>0) k=lut(k); if(u_hdr==1) k=sdr2hlg(k); } c.rgb=k*c.a; } o=c*cov; }`;
export const GRADE =
  HEAD +
  HDRLIB +
  `
uniform int u_hdr; vec3 L_(vec3 c){ return u_hdr==1?hlg3(max(c,0.)):sign(c)*pow(abs(c),vec3(2.2)); } vec3 G_(vec3 l){ return u_hdr==1?hlgO3(l):sign(l)*pow(abs(l),vec3(1./2.2)); }
uniform sampler2D u_tex,u_curves; uniform sampler3D u_lut; uniform int u_lutN; uniform vec3 u_dmin,u_dmax; uniform float u_lutMix;
uniform float u_exposure,u_contrast,u_pivot,u_sat,u_vib,u_hi,u_sh,u_wh,u_bl,u_hue; uniform vec3 u_wb,u_lift,u_gamma,u_gain,u_offset; uniform int u_hasCurves,u_hasHue,u_ns,u_show;
uniform vec4 u_s1[4],u_s2[4],u_s3[4],u_s4[4]; uniform sampler2D u_mask,u_maskB,u_maskC,u_maskD; uniform int u_hasMask; uniform vec4 u_box;
float mk(int i,vec2 q){ return i==0?texture(u_mask,q).r:i==1?texture(u_maskB,q).r:i==2?texture(u_maskC,q).r:texture(u_maskD,q).r; }
vec3 hsl(vec3 c){ float a=max(c.r,max(c.g,c.b)),b=min(c.r,min(c.g,c.b)),d=a-b,l=(a+b)*.5,h=0.; if(d>1e-5){ if(a==c.r)h=mod((c.g-c.b)/d,6.); else if(a==c.g)h=(c.b-c.r)/d+2.; else h=(c.r-c.g)/d+4.; h/=6.; } return vec3(h,d/max(a,.0001)*smoothstep(0.,.06,a),l); }
vec3 rot(vec3 c,float a){ const vec3 k=vec3(.57735); return c*cos(a)+cross(k,c)*sin(a)+k*dot(k,c)*(1.-cos(a)); }
vec3 sat(vec3 c,float s){ return luma(c)+(c-luma(c))*s; }
vec3 expo(vec3 c,float e){ return e==0.?c:sign(c)*pow(abs(c),vec3(2.2))*exp2(e); }
vec3 cont(vec3 c,float k,float p){ return (c-p)*k+p; }
float cv(int i,float x){ float y=clamp(x,0.,1.); vec4 t=texture(u_curves,vec2(y*255./256.+.5/256.,.25)); return t[i]+(x-y); }
float band(float x,float lo,float hi,float s){ return smoothstep(lo-s,lo,x)*(1.-smoothstep(hi,hi+s,x)); }
void main(){ vec4 t=texture(u_tex,v_uv); if(t.a<=0.){o=t;return;} vec3 c=t.rgb/t.a;
 vec3 l=L_(c)*exp2(u_exposure)*u_wb; c=G_(l);
 float y=clamp(luma(c),0.,1.); float hw=smoothstep(.35,1.,y),sw=1.-smoothstep(0.,.6,y); float m=u_hi*.25*hw*(1.-.5*hw)+u_sh*.25*sw*smoothstep(-.02,.12,y+.02)*(1.-.3*sw); c*=max(0.,1.+m/max(y,.08)*1.); c=c+u_wh*.2*pow(max(c,0.),vec3(3.))+u_bl*.12*pow(max(1.-c,0.),vec3(4.));
 c=cont(c,u_contrast,u_pivot); c=c*(u_gain-u_lift)+u_lift+u_offset; c=sign(c)*pow(abs(c),1./max(u_gamma,vec3(.05)));
 if(u_hasCurves==1) c=vec3(cv(0,c.r),cv(1,c.g),cv(2,c.b));
 if(u_hue!=0.) c=rot(c,u_hue); vec3 h=hsl(clamp(c,0.,1.)); float s=u_sat*(1.+u_vib*(1.-h.y)*step(.001,h.y)); 
 if(u_hasHue==1){ vec4 q=texture(u_curves,vec2(h.x*255./256.+.5/256.,.75)),w=texture(u_curves,vec2(clamp(luma(c),0.,1.)*255./256.+.5/256.,.75)); s*=mix(1.,q.r,smoothstep(.02,.12,h.y))*w.b; c=rot(c,q.g*smoothstep(.02,.12,h.y)); }
 c=sat(c,s);
 vec3 base=c; float shown=0.;
 for(int i=0;i<u_ns;i++){ vec3 k=hsl(clamp(base,0.,1.)); float dh=abs(fract(k.x-u_s1[i].x+.5)-.5)*2.; float sf=u_s3[i].x+.002; float w=(1.-smoothstep(u_s1[i].y,u_s1[i].y+sf,dh))*band(k.y,u_s1[i].z,u_s1[i].w,sf)*band(luma(base),u_s2[i].x,u_s2[i].y,sf); if(u_s1[i].y>=1.) w=band(k.y,u_s1[i].z,u_s1[i].w,sf)*band(luma(base),u_s2[i].x,u_s2[i].y,sf);
  if(u_s4[i].y>.5&&u_hasMask==1) w*=mk(i,(v_uv-u_box.xy)/(u_box.zw-u_box.xy)); if(u_s4[i].x>.5) w=1.-w; if(u_show==i) shown=w; if(w<=0.) continue; vec3 e=c; vec3 L=L_(e)*exp2(u_s2[i].z)*vec3(1.+u_s3[i].z*.3,1.,1.-u_s3[i].z*.3); e=G_(L); e=cont(e,1.+u_s3[i].w,u_pivot); e=rot(e,u_s3[i].y); e=sat(e,u_s2[i].w); c=mix(c,e,w); }
 if(u_lutN>0){ vec3 q=clamp((c-u_dmin)/(u_dmax-u_dmin),0.,1.); float n=float(u_lutN); c=mix(c,texture(u_lut,q*(n-1.)/n+.5/n).rgb,u_lutMix); }
 if(u_show>=0) c=mix(vec3(.18),c,shown);
 o=vec4(max(c,0.)*t.a,t.a); }`;
/** Transform a layer into the frame and blend it with what is below, in one pass. */
export const COMP =
  HEAD +
  `
uniform sampler2D u_back,u_layer; uniform int u_blend,u_ns; uniform mat3 u_inv[9]; uniform float u_opacity; uniform vec2 u_size; uniform vec4 u_box; uniform sampler2D u_mask; uniform int u_hasMask; uniform int u_hq;
/* Lanczos-3 resize for exports. When shrinking, the filter widens so every source pixel counts; when enlarging, it keeps edges crisp. */
float lz(float x){ x=abs(x); if(x<1e-4) return 1.; if(x>=3.) return 0.; float a=3.14159265*x; return 3.*sin(a)*sin(a/3.)/(a*a); }
vec4 hq(vec2 u,vec2 dx,vec2 dy){ vec2 sz=vec2(textureSize(u_layer,0)),t=u*sz-.5; vec2 s=clamp(vec2(length(vec2(dx.x,dy.x)),length(vec2(dx.y,dy.y)))*sz,1.,3.05); vec2 r=round(t); if(all(lessThan(abs(s-1.),vec2(.002)))&&all(lessThan(abs(t-r),vec2(.004)))) return texelFetch(u_layer,ivec2(clamp(r,vec2(0),sz-1.)),0);
 ivec2 lo=ivec2(ceil(t-3.*s)),hi=ivec2(floor(t+3.*s)),m=ivec2(sz)-1; vec4 c=vec4(0),a=vec4(1e9),b=vec4(-1e9); float w=0.; for(int y=lo.y;y<=hi.y;y++){ float wy=lz((float(y)-t.y)/s.y); if(wy==0.) continue; for(int x=lo.x;x<=hi.x;x++){ float k=wy*lz((float(x)-t.x)/s.x); vec4 q=texelFetch(u_layer,clamp(ivec2(x,y),ivec2(0),m),0); c+=q*k; w+=k; if(abs(float(x)-t.x)<s.x&&abs(float(y)-t.y)<s.y){ a=min(a,q); b=max(b,q); } } } c/=w; return mix(c,clamp(c,a,b),max(s.x,s.y)>1.05?.4:.85); }
vec4 L(vec2 p){ vec4 s=vec4(0); for(int i=0;i<u_ns;i++){ vec3 q=u_inv[i]*vec3(p,1.); if(q.z<=0.) continue; vec2 u=q.xy/q.z; vec2 f=max(fwidth(u),1e-6); vec2 e=clamp(min(u,1.-u)/f+.5,0.,1.); if(e.x*e.y<=0.) continue; vec2 lu=mix(u_box.xy,u_box.zw,u); vec4 c=u_hq==1?hq(lu,dFdx(u)*(u_box.zw-u_box.xy),dFdy(u)*(u_box.zw-u_box.xy)):texture(u_layer,lu); s+=c*e.x*e.y; } return s/float(u_ns); }
float lm(vec3 c){return dot(c,vec3(.3,.59,.11));} vec3 cc(vec3 c){ float l=lm(c),n=min(c.r,min(c.g,c.b)),x=max(c.r,max(c.g,c.b)); if(n<0.)c=l+(c-l)*l/(l-n+1e-6); if(x>1.)c=l+(c-l)*(1.-l)/(x-l+1e-6); return c; } vec3 sl(vec3 c,float l){return cc(c+l-lm(c));} float st(vec3 c){return max(c.r,max(c.g,c.b))-min(c.r,min(c.g,c.b));} vec3 ss(vec3 c,float s){ float n=min(c.r,min(c.g,c.b)),d=st(c); return d>1e-6?(c-n)*s/d:vec3(0); }
vec3 bl(vec3 b,vec3 s){ int m=u_blend; if(m==1)return b*s; if(m==2)return b+s-b*s; if(m==3)return mix(2.*b*s,1.-2.*(1.-b)*(1.-s),step(.5,b)); if(m==4)return min(b,s); if(m==5)return max(b,s); if(m==6)return min(vec3(1),b/max(1.-s,1e-4)); if(m==7)return 1.-min(vec3(1),(1.-b)/max(s,1e-4)); if(m==8)return mix(2.*b*s,1.-2.*(1.-b)*(1.-s),step(.5,s));
 if(m==9){ vec3 d=mix(((16.*b-12.)*b+4.)*b,sqrt(max(b,0.)),step(.25,b)); return mix(b-(1.-2.*s)*b*(1.-b),b+(2.*s-1.)*(d-b),step(.5,s)); } if(m==10)return abs(b-s); if(m==11)return b+s-2.*b*s; if(m==12)return b+s; if(m==13)return max(b-s,0.); if(m==14)return sl(ss(s,st(b)),lm(b)); if(m==15)return sl(ss(b,st(s)),lm(b)); if(m==16)return sl(s,lm(b)); if(m==17)return sl(b,lm(s)); return s; }
void main(){ vec4 b=texture(u_back,v_uv); vec4 s=L(v_uv*u_size)*u_opacity; if(u_hasMask==1) s*=texture(u_mask,v_uv).r; if(u_blend==0||s.a<=0.){ o=s+b*(1.-s.a); return; } vec3 bc=b.a>0.?clamp(b.rgb/b.a,0.,1.):vec3(0),sc=clamp(s.rgb/s.a,0.,1.); vec3 r=bl(bc,sc); o=vec4(s.rgb*(1.-b.a)+b.rgb*(1.-s.a)+r*s.a*b.a, s.a+b.a*(1.-s.a)); }`;
export const COPY = HEAD + `uniform sampler2D u_tex; void main(){ o=texture(u_tex,v_uv); }`;
export const MASK =
  HEAD +
  `uniform sampler2D u_tex,u_mask; uniform vec4 u_box; void main(){ vec2 q=(v_uv-u_box.xy)/(u_box.zw-u_box.xy); o=texture(u_tex,v_uv)*texture(u_mask,q).r; }`;
/** Adjustment layers: blend processed picture over the original by mask and opacity. */
export const MIXM =
  HEAD +
  `uniform sampler2D u_a,u_b,u_mask; uniform int u_hasMask; uniform float u_opacity; void main(){ float m=u_opacity*(u_hasMask==1?texture(u_mask,v_uv).r:1.); o=mix(texture(u_a,v_uv),texture(u_b,v_uv),m); }`;
/** Cut-out: keep the person, or keep them sharp over a blurred or darkened background. */
export const MATTE =
  HEAD +
  `uniform sampler2D u_tex,u_bg,u_matte; uniform vec4 u_box; uniform vec2 u_flip,u_lim; uniform int u_mode; void main(){ vec4 c=texture(u_tex,v_uv); vec2 q=(v_uv-u_box.xy)/(u_box.zw-u_box.xy); q=mix(q,1.-q,u_flip); float a=smoothstep(u_lim.x,u_lim.y,texture(u_matte,q).r); if(u_mode==0){o=c*a;return;} if(u_mode==1){o=c*(1.-a);return;} vec4 b=texture(u_bg,v_uv); vec3 k=b.a>.004?b.rgb/b.a:c.rgb; o=vec4(mix(k*c.a,c.rgb,a),c.a); }`;
export const PRESENT =
  HEAD +
  HDRLIB +
  `uniform sampler2D u_tex; uniform vec4 u_bg; uniform int u_check,u_hdr; uniform vec2 u_size; void main(){ vec4 c=texture(u_tex,vec2(v_uv.x,1.-v_uv.y)); if(u_hdr==1&&c.a>0.) c.rgb=hlg2sdr(c.rgb/c.a)*c.a; vec3 b=u_bg.rgb; if(u_check==1){ vec2 g=floor(gl_FragCoord.xy/10.); b=vec3(mod(g.x+g.y,2.)<1.?.32:.24); } o=vec4(clamp(c.rgb+b*(1.-c.a),0.,1.),1.); }`;
/** RGB to planar YUV bytes, packed four to a texel so any driver can read them back quickly. */
export const PACK =
  HEAD +
  HDRLIB +
  `uniform int u_map; /* 0 as is, 1 HLG to standard, 2 HLG, 3 HLG to PQ */ vec3 mp(vec3 c){ if(u_map==1) return hlg2sdr(c); if(u_map==3){ vec3 n=hlgLight(c)*.1; return vec3(pqO(n.r),pqO(n.g),pqO(n.b)); } return c; } float yy(vec3 r){ return dot(r,u_map>=2?Y20:vec3(.2126,.7152,.0722)); }uniform sampler2D u_tex; uniform ivec2 u_wh,u_sub; uniform int u_tw,u_hi,u_alpha,u_seed; uniform vec4 u_bg; uniform float u_dith;
vec4 at(vec2 p){ vec4 c=texture(u_tex,p/vec2(u_wh)); if(u_alpha==1) return vec4(c.a>0.?clamp(mp(c.rgb/c.a),0.,1.):vec3(0),c.a); return vec4(clamp(mp(c.rgb+u_bg.rgb*(1.-c.a)),0.,1.),1.); }
float smp(int i){ int n=u_wh.x*u_wh.y,cw=u_wh.x/u_sub.x,m=cw*(u_wh.y/u_sub.y); float v;
 if(i<n){ v=16.+219.*yy(at(vec2(i%u_wh.x,i/u_wh.x)+.5).rgb); } else if(i<n+2*m){ i-=n; bool V=i>=m; if(V)i-=m; vec2 c=vec2(float(i%cw*u_sub.x)+.5,(float(i/cw)+.5)*float(u_sub.y)); vec3 r=u_sub.x==2?(at(c-vec2(.5,0)).rgb+at(c+vec2(.5,0)).rgb)*.5:at(c).rgb; float y=yy(r); v=128.+224.*(V?(r.r-y)/(u_map>=2?1.4746:1.5748):(r.b-y)/(u_map>=2?1.8814:1.8556)); } else { i-=n+2*m; if(i>=n) return 0.; return at(vec2(i%u_wh.x,i/u_wh.x)+.5).a*(u_hi==1?1023.:255.); }
 float d=(hash(vec2(i%u_wh.x,i/u_wh.x)+float(u_seed)*vec2(17.,31.))-.5)*u_dith; return u_hi==1?clamp(floor(v*4.+d+.5),0.,1023.):clamp(floor(v+d+.5),0.,255.); }
void main(){ ivec2 p=ivec2(gl_FragCoord.xy); int b=p.y*u_tw+p.x; if(u_hi==1){ float x=smp(b*2),y=smp(b*2+1); float xh=floor(x/256.),yh=floor(y/256.); o=vec4(x-xh*256.,xh,y-yh*256.,yh)/255.; } else o=vec4(smp(b*4),smp(b*4+1),smp(b*4+2),smp(b*4+3))/255.; }`;
export const OUTRGBA =
  HEAD +
  `uniform sampler2D u_tex; uniform int u_straight; void main(){ vec4 c=texture(u_tex,v_uv); vec3 r=u_straight==1&&c.a>0.?c.rgb/c.a:c.rgb; o=vec4(clamp(r,0.,1.),c.a); }`;
export const FX_HEAD =
  HEAD + `uniform sampler2D u_tex,u_orig; uniform vec2 u_size,u_dir; uniform float u_time,u_px,u_down; uniform vec4 u_box;\n`;
export const TR_HEAD =
  HEAD +
  `uniform sampler2D u_a_,u_b_; uniform float u_p,u_ratio,u_time; vec4 A(vec2 p){return texture(u_a_,p);} vec4 B(vec2 p){return texture(u_b_,p);} float ease(float x){return x<.5?4.*x*x*x:1.-pow(-2.*x+2.,3.)/2.;} vec4 over(vec4 a,vec4 b){return a+b*(1.-a.a);}\n`;

/** A saved selection as a mask. Its edge is pulled onto the real edges in the picture by weighing neighbors with a similar color. */
export const M_MAGIC =
  HEAD +
  `uniform sampler2D u_sel,u_pic; uniform vec4 u_box; uniform vec2 u_flip; uniform float u_snap; uniform vec2 u_lim;
vec3 P(vec2 q){ return texture(u_pic,mix(u_box.xy,u_box.zw,q)).rgb; } float A(vec2 q){ return texture(u_sel,mix(q,1.-q,u_flip)).r; }
void main(){ float a=A(v_uv); if(u_snap>0.){ vec2 t=1./vec2(textureSize(u_sel,0)); float lo=a,hi=a; for(int i=0;i<8;i++){ float g=float(i)*.7853982; float b=A(v_uv+vec2(cos(g),sin(g))*t*4.); lo=min(lo,b); hi=max(hi,b); }
  if(hi-lo>.08){ vec3 c=P(v_uv); float s=0.,w=0.; for(int y=-3;y<=3;y++) for(int x=-3;x<=3;x++){ vec2 q=v_uv+vec2(x,y)*t*1.6; vec3 d=P(q)-c; float k=exp(-dot(d,d)*mix(20.,400.,u_snap)-float(x*x+y*y)*.06); s+=A(q)*k; w+=k; } a=mix(a,s/w,min(1.,u_snap*1.4)); } } o=vec4(vec3(smoothstep(u_lim.x,u_lim.y,a)),1.); }`;
/** Mask from a color or brightness range. */
export const M_RANGE =
  HEAD +
  `uniform sampler2D u_pic; uniform vec4 u_box; uniform vec4 u_r1; uniform vec3 u_r2; uniform int u_lum;
float band(float x,float lo,float hi,float s){ return smoothstep(lo-s,lo,x)*(1.-smoothstep(hi,hi+s,x)); } void main(){ vec4 t=texture(u_pic,mix(u_box.xy,u_box.zw,v_uv)); vec3 c=t.a>0.?clamp(t.rgb/t.a,0.,1.):vec3(0); float a=max(c.r,max(c.g,c.b)),b=min(c.r,min(c.g,c.b)),d=a-b,h=0.,y=dot(c,vec3(.2126,.7152,.0722)),sf=u_r2.z+.002; if(d>1e-5){ if(a==c.r)h=mod((c.g-c.b)/d,6.); else if(a==c.g)h=(c.b-c.r)/d+2.; else h=(c.r-c.g)/d+4.; h/=6.; } float s=d/max(a,.0001)*smoothstep(0.,.06,a),dh=abs(fract(h-u_r1.x+.5)-.5)*2.; float w=band(y,u_r2.x,u_r2.y,sf); if(u_lum==0){ w*=band(s,u_r1.z,u_r1.w,sf); if(u_r1.y<1.) w*=1.-smoothstep(u_r1.y,u_r1.y+sf,dh); } o=vec4(vec3(w*t.a),1.); }`;
/** Grow or shrink a mask along one direction. */
export const M_GROW =
  HEAD +
  `uniform sampler2D u_tex; uniform vec2 u_dir; uniform float u_r; void main(){ vec2 t=u_dir/vec2(textureSize(u_tex,0)); float r=abs(u_r),m=texture(u_tex,v_uv).r; int n=int(min(24.,ceil(r))); for(int i=1;i<=n;i++){ float k=r*float(i)/float(n); float a=texture(u_tex,v_uv+t*k).r,b=texture(u_tex,v_uv-t*k).r; m=u_r>0.?max(m,max(a,b)):min(m,min(a,b)); } o=vec4(vec3(m),1.); }`;
export const M_BLUR =
  HEAD +
  `uniform sampler2D u_tex; uniform vec2 u_dir; uniform float u_r; void main(){ vec2 t=u_dir/vec2(textureSize(u_tex,0)); float s=0.,w=0.,n=min(24.,ceil(u_r*2.5)); for(float i=-n;i<=n;i++){ float d=i/n*u_r*2.5,k=exp(-d*d/(2.*u_r*u_r)); s+=texture(u_tex,v_uv+t*d).r*k; w+=k; } o=vec4(vec3(s/w),1.); }`;
/** Add one mask to those before it. */
export const M_JOIN =
  HEAD +
  `uniform sampler2D u_a,u_b; uniform int u_mode,u_inv; uniform float u_op; void main(){ float a=texture(u_a,v_uv).r,b=texture(u_b,v_uv).r; if(u_inv==1) b=1.-b; float r=u_mode==0?a+(1.-a)*b*u_op:u_mode==1?a*(1.-b*u_op):a*mix(1.,b,u_op); o=vec4(vec3(r),1.); }`;
/** Keep the change only inside the mask. */
export const M_MIX =
  HEAD +
  `uniform sampler2D u_a,u_b,u_mask; uniform vec4 u_box; uniform int u_inv; void main(){ vec2 q=(v_uv-u_box.xy)/(u_box.zw-u_box.xy); float m=texture(u_mask,q).r; if(any(lessThan(q,vec2(0)))||any(greaterThan(q,vec2(1)))) m=0.; if(u_inv==1) m=1.-m; o=mix(texture(u_a,v_uv),texture(u_b,v_uv),m); }`;
/** Show the mask over the picture, or by itself. */
export const M_VIEW =
  HEAD +
  `uniform sampler2D u_tex,u_mask; uniform vec4 u_box; uniform int u_bw; void main(){ vec2 q=(v_uv-u_box.xy)/(u_box.zw-u_box.xy); vec4 c=texture(u_tex,v_uv); float m=texture(u_mask,q).r; if(any(lessThan(q,vec2(0)))||any(greaterThan(q,vec2(1)))){ o=c; return; } if(u_bw==1){ o=vec4(vec3(m),1.); return; } float e=length(vec2(dFdx(m),dFdy(m))); vec3 t=mix(c.rgb,vec3(.95,.16,.42)*c.a,m*.5); o=vec4(mix(t,vec3(1.)*c.a,clamp(e*1.6,0.,.85)),c.a); }`;
