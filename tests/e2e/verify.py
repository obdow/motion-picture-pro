import subprocess, numpy as np, sys, json, os
T=os.environ.get('MPP_TEST',os.path.join(os.path.dirname(os.path.abspath(__file__)),'../../.test'))+'/'; O=T+'out/'; M=T+'m/'
def frames(f,w,h,ss=None):
    r=subprocess.run(['ffmpeg','-v','error','-i',f,'-f','rawvideo','-pix_fmt','rgb24','-vf',f'scale={w}:{h}:in_color_matrix=bt709','-'],capture_output=True).stdout
    return np.frombuffer(r,np.uint8).reshape(-1,h,w,3)
def codes(F):
    h,w=F.shape[1:3]; b=w/32; return [sum(1<<k for k in range(16) if f[int(b/2),int((k+.5)*b),0]>128) for f in F]
def pcm(f,ss=0,t=None):
    a=['ffmpeg','-v','error','-ss',str(ss),'-i',f]+(['-t',str(t)] if t else [])+['-ac','1','-ar','48000','-f','f32le','-']; return np.frombuffer(subprocess.run(a,capture_output=True).stdout,np.float32)
F=frames(O+'cuts.mp4',1920//2,1080//2); c=codes(F); want=[60+i for i in range(90)]+[300+i for i in range(90)]; print('cuts frames',len(c),'bad',sum(a!=b for a,b in zip(c,want)))
S=frames(M+'camA.mp4',960,540); d=[np.abs(F[i].astype(int)-S[want[i]].astype(int)).mean((0,1)) for i in (0,45,100)]; print('mean abs color error per channel',[x.round(2).tolist() for x in d]); print('signed',(F[45].astype(int)-S[want[45]].astype(int)).mean((0,1)).round(2))
a=pcm(O+'cuts.mp4'); b=pcm(M+'camA.mp4',2,3); n=min(len(a),len(b),48000*3); x=np.correlate(a[4800:4800+48000],b[4800-960:4800+48000+960],'valid') if 0 else None
def lag(a,b,R=1500):
    n=min(len(a),len(b))-2*R; q=a[R:R+n]; best=max(range(-R,R+1),key=lambda k:float(np.dot(q[::7],b[R+k:R+k+n][::7]))); return best
print('audio lag samples (first cut)',lag(a[:144000],b[:144000]),'second',lag(a[144000:],pcm(M+'camA.mp4',10,3)))
c=codes(frames(O+'f60.mp4',960,540)); print('60fps',len(c),c[:6],c[-3:])
print(subprocess.run(f"ffmpeg -hide_banner -i {O}loud.mp4 -af ebur128=peak=true -f null - 2>&1 | grep -E 'I:|Peak:' | tail -2",shell=True,capture_output=True,text=True).stdout)
for f in ['k4.mp4','a.mp4','p.mov','p4.mov','d.mov','w.webm','g.gif','w.wav','m.mp3']:
    j=json.loads(subprocess.run(['ffprobe','-v','error','-count_frames','-show_entries','stream=codec_name,profile,pix_fmt,width,height,nb_read_frames,color_space,codec_tag_string,duration','-of','json',O+f],capture_output=True,text=True).stdout)['streams']
    print(f,[(s.get('codec_name'),s.get('profile'),s.get('pix_fmt'),s.get('width'),s.get('nb_read_frames'),s.get('color_space'),s.get('codec_tag_string'),s.get('duration')) for s in j], (codes(frames(O+f,960,540)[[0,-1]]) if not f.endswith(('wav','mp3')) else ''))
