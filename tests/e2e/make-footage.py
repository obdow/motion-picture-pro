import numpy as np, subprocess, sys, cv2
def enc(name,w,h,fps,n,args,hue=0,audio=None):
    a=['-i',audio] if audio else []
    p=subprocess.Popen(['ffmpeg','-v','error','-y','-f','rawvideo','-pix_fmt','rgb24','-s',f'{w}x{h}','-r',fps,'-i','-',*a,*(['-map','0:v','-map','1:a','-shortest','-c:a','aac','-b:a','192k'] if a else []),*args,name],stdin=subprocess.PIPE)
    yy,xx=np.mgrid[0:h,0:w]; base=np.stack([(xx*200//w+30),(yy*180//h+40),((xx+yy)*140//(w+h)+60)],-1).astype(np.uint8); base=np.roll(base,hue,-1).copy()
    b=w//32
    for i in range(n):
        f=base.copy()
        for k in range(16): f[0:b,k*b:(k+1)*b]=255 if (i>>k)&1 else 0
        cx=int(w*(.2+.6*i/n)); cv2.circle(f,(cx,h//2+int(h*.1*np.sin(i/9))),h//10,(240,240,235),-1); cv2.circle(f,(cx,h//2+int(h*.1*np.sin(i/9))),h//25,(200,40,30),-1)
        cv2.putText(f,str(i),(w//30,h-h//15),cv2.FONT_HERSHEY_SIMPLEX,h/300,(255,255,255),h//100)
        p.stdin.write(f.tobytes())
    p.stdin.close();p.wait()
V='voice10.wav'
subprocess.run('ffmpeg -v error -y -stream_loop 2 -i ../voice.wav -t 24 -ar 48000 -ac 2 voice10.wav',shell=True)
x=['-c:v','libx264','-preset','veryfast','-crf','14','-pix_fmt','yuv420p','-g','60','-bf','2','-colorspace','bt709','-color_primaries','bt709','-color_trc','bt709']
v709=['-vf','scale=out_color_matrix=bt709:out_range=tv']
enc('camA.mp4',1920,1080,'30',600,v709+x,0,V)
enc('camB.mp4',1280,720,'30000/1001',450,v709+x,1)
enc('film24.mov',1920,804,'24000/1001',200,['-vf','scale=out_color_matrix=bt709','-c:v','prores_ks','-profile:v','3','-pix_fmt','yuv422p10le','-colorspace','bt709'],2)
enc('phone.mp4',1280,720,'30',150,v709+x,0,V)
subprocess.run('ffmpeg -v error -y -display_rotation 90 -i phone.mp4 -c copy phone_rot.mp4 && rm phone.mp4',shell=True)
enc('hlg.mp4',1920,1080,'30',120,['-vf','scale=out_color_matrix=bt2020:out_range=tv','-c:v','libx265','-preset','ultrafast','-crf','16','-pix_fmt','yuv420p10le','-tag:v','hvc1','-colorspace','bt2020nc','-color_primaries','bt2020','-color_trc','arib-std-b67','-x265-params','log-level=error'],0)
# green screen: subject on green
w,h=1280,720
p=subprocess.Popen(['ffmpeg','-v','error','-y','-f','rawvideo','-pix_fmt','rgb24','-s',f'{w}x{h}','-r','30','-i','-',*v709,*x,'green.mp4'],stdin=subprocess.PIPE)
for i in range(90):
    f=np.zeros((h,w,3),np.uint8); f[:]=(20,190,60); cv2.ellipse(f,(w//2+int(60*np.sin(i/10)),h//2+80),(130,220),0,0,360,(200,120,90),-1); cv2.circle(f,(w//2+int(60*np.sin(i/10)),h//2-150),90,(225,170,140),-1); f=cv2.GaussianBlur(f,(5,5),0); p.stdin.write(f.tobytes())
p.stdin.close();p.wait()
p=subprocess.Popen(['ffmpeg','-v','error','-y','-f','rawvideo','-pix_fmt','rgba','-s',f'{w}x{h}','-r','30','-i','-','-c:v','prores_ks','-profile:v','4','-pix_fmt','yuva444p10le','alpha.mov'],stdin=subprocess.PIPE)
for i in range(60):
    f=np.zeros((h,w,4),np.uint8); f[...,:3]=(230,60,40); f[...,3]=0; cv2.circle(f,(300+i*8,360),120,(230,60,40,255),-1); p.stdin.write(f.tobytes())
p.stdin.close();p.wait()
