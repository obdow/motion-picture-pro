"""Makes every clip the tests and the guide pictures use, so none of them have to live in the repository.
   python tests/media/make.py [output folder]     Default: .test/ next to the code. Already made files are kept.
   Needs ffmpeg, gcc, git, numpy, opencv-python-headless and scikit-image."""
import os, subprocess, sys, tarfile, shutil, numpy as np, cv2
HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.dirname(os.path.dirname(HERE)); SAMPLES = os.path.join(HERE, 'samples')
OUT = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.environ.get('MPP_TEST', os.path.join(ROOT, '.test'))); DL = os.path.join(OUT, 'downloads')
SHERPA = 'https://github.com/k2-fsa/sherpa-onnx/releases/download/'
EDGETAM = '7711e012a30a2402c4eaab637bdb00a521302c91'
for d in ('m', 'q', 'v', 'demo', 'out', 'downloads'): os.makedirs(os.path.join(OUT, d), exist_ok=True)

def sh(*a, **k): subprocess.run([str(x) for x in a], check=True, **k)
def ff(*a): sh('ffmpeg', '-v', 'error', '-nostdin', '-y', *a)
def at(*p): return os.path.join(OUT, *p)
def need(*p):
    """True when the file still has to be made."""
    if os.path.exists(at(*p)): return False
    print('Making', '/'.join(p), flush=True); return True
def sample(n): return os.path.join(SAMPLES, n)
def fetch(url, name):
    f = os.path.join(DL, name)
    if not os.path.exists(f): sh('curl', '-fsSL', '--retry', '3', '-o', f + '.part', url); os.replace(f + '.part', f)
    return f

BT709 = ['-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'bt709']
V709 = ['-vf', 'scale=out_color_matrix=bt709:out_range=tv']
X264 = ['-c:v', 'libx264', '-preset', 'veryfast', '-crf', '14', '-pix_fmt', 'yuv420p', '-g', '60', '-bf', '2', *BT709]

def write(name, w, h, fps, frames, args, audio=None, alpha=False):
    """Encodes a series of pictures. The file only appears once it is complete."""
    tmp = at(os.path.dirname(name), 'making-' + os.path.basename(name))
    p = subprocess.Popen(['ffmpeg', '-v', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'rgba' if alpha else 'rgb24', '-s', f'{w}x{h}', '-r', fps, '-i', '-', *(['-i', audio] if audio else []), *args, *(['-map', '0:v', '-map', '1:a', '-shortest', '-c:a', 'aac', '-b:a', '192k'] if audio else []), tmp], stdin=subprocess.PIPE)
    for f in frames: p.stdin.write(f.tobytes())
    p.stdin.close()
    if p.wait(): raise SystemExit('ffmpeg failed on ' + name)
    os.replace(tmp, at(name))

def chart(w, h, n, hue=0):
    """A colored card with a moving target. The bars at the top spell the frame number in binary, so tests can tell which frame they see."""
    yy, xx = np.mgrid[0:h, 0:w]; base = np.stack([(xx * 200 // w + 30), (yy * 180 // h + 40), ((xx + yy) * 140 // (w + h) + 60)], -1).astype(np.uint8); base = np.roll(base, hue, -1).copy(); b = w // 32
    for i in range(n):
        f = base.copy()
        for k in range(16): f[0:b, k * b:(k + 1) * b] = 255 if (i >> k) & 1 else 0
        c = (int(w * (.2 + .6 * i / n)), h // 2 + int(h * .1 * np.sin(i / 9)))
        cv2.circle(f, c, h // 10, (240, 240, 235), -1); cv2.circle(f, c, h // 25, (200, 40, 30), -1)
        cv2.putText(f, str(i), (w // 30, h - h // 15), cv2.FONT_HERSHEY_SIMPLEX, h / 300, (255, 255, 255), h // 100); yield f

# Speech: two test sentences that come with the speech model, 2.5 seconds apart, with a little room noise.
if need('m', 'voice10.wav'):
    n = 'sherpa-onnx-nemo-parakeet_tdt_ctc_110m-en-36000-int8'; t = os.path.join(ROOT, 'vendor/tmp/asr.tar.bz2')
    with tarfile.open(t if os.path.exists(t) else fetch(f'{SHERPA}asr-models/{n}.tar.bz2', 'asr.tar.bz2')) as z:
        for k in '01': open(os.path.join(DL, k + '.wav'), 'wb').write(z.extractfile(f'./{n}/test_wavs/{k}.wav').read())
    ff('-i', os.path.join(DL, '0.wav'), '-i', os.path.join(DL, '1.wav'), '-filter_complex', '[0]aresample=48000,apad=pad_dur=2.5[a];[1]aresample=48000,apad=pad_dur=2.5[b];[a][b]concat=n=2:v=0:a=1,atrim=0:10.9276[v];anoisesrc=r=48000:a=0.008:c=pink:seed=3:d=10.9276[n];[v][n]amix=2:normalize=0,aformat=channel_layouts=stereo[o]', '-map', '[o]', os.path.join(DL, 'voice.wav'))
    ff('-stream_loop', '2', '-i', os.path.join(DL, 'voice.wav'), '-t', '24', '-ar', '48000', '-ac', '2', at('m', 'voice10.wav'))
V = at('m', 'voice10.wav')
if need('m', 'four.wav'): shutil.copy(fetch(SHERPA + 'speaker-segmentation-models/0-four-speakers-zh.wav', 'four.wav'), at('m', 'four.wav'))
for n in ('beat', 'bt_dnb', 'bt_hiphop', 'bt_house', 'bt_rock'):
    if need('m', n + '.wav'): ff('-i', sample(n + '.opus'), '-ac', '1', '-ar', '48000', at('m', n + '.wav'))
if need('m', 'tone.wav'): ff('-f', 'lavfi', '-i', 'aevalsrc=0.0442*sin(2*PI*440*t)|0.0442*sin(2*PI*440*t):s=44100:d=8', at('m', 'tone.wav'))
if need('m', 'still.png'): ff('-f', 'lavfi', '-i', 'testsrc2=s=2400x1600', '-frames:v', '1', at('m', 'still.png'))
for n in ('music.mp3', 'tinted.mp4'):
    if need('m', n): shutil.copy(sample(n), at('m', n))

# Cameras, a film clip, a phone clip on its side and an HDR clip.
if need('m', 'camA.mp4'): write('m/camA.mp4', 1920, 1080, '30', chart(1920, 1080, 600), V709 + X264, V)
if need('m', 'camB.mp4'):  # Started 3.217 seconds after camera A, with a thinner, noisier microphone.
    ff('-i', V, '-filter_complex', '[0]atrim=3.217,asetpts=PTS-STARTPTS,highpass=f=250,volume=0.6[a];anoisesrc=r=48000:a=0.03:seed=5:d=21[n];[a][n]amix=2:normalize=0:duration=shortest,aformat=channel_layouts=stereo[o]', '-map', '[o]', os.path.join(DL, 'camB.wav'))
    write('m/camB.mp4', 1280, 720, '30000/1001', chart(1280, 720, 450, 1), V709 + X264, os.path.join(DL, 'camB.wav'))
if need('m', 'spkA.mp4'): write('m/spkA.mp4', 1920, 1080, '30', chart(1920, 1080, 1680), V709 + X264, at('m', 'four.wav'))
if need('m', 'spkB.mp4'):  # The second camera of the same conversation starts two seconds later.
    ff('-ss', '2', '-i', at('m', 'four.wav'), os.path.join(DL, 'late.wav'))
    write('m/spkB.mp4', 1280, 720, '30000/1001', chart(1280, 720, 1619, 1), V709 + X264, os.path.join(DL, 'late.wav'))
if need('m', 'film24.mov'): write('m/film24.mov', 1920, 804, '24000/1001', chart(1920, 804, 200, 2), ['-vf', 'scale=out_color_matrix=bt709', '-c:v', 'prores_ks', '-profile:v', '3', '-pix_fmt', 'yuv422p10le', '-colorspace', 'bt709'])
if need('m', 'phone_rot.mp4'):
    write('downloads/phone.mp4', 1280, 720, '30', chart(1280, 720, 150), V709 + X264, V); ff('-display_rotation', '90', '-i', at('downloads', 'phone.mp4'), '-c', 'copy', at('m', 'phone_rot.mp4'))
if need('m', 'hlg.mp4'): write('m/hlg.mp4', 1920, 1080, '30', chart(1920, 1080, 120), ['-vf', 'scale=out_color_matrix=bt2020:out_range=tv', '-c:v', 'libx265', '-preset', 'ultrafast', '-crf', '16', '-pix_fmt', 'yuv420p10le', '-tag:v', 'hvc1', '-colorspace', 'bt2020nc', '-color_primaries', 'bt2020', '-color_trc', 'arib-std-b67', '-x265-params', 'log-level=error'])

# A figure on a green screen, a disc on a transparent picture, and a real portrait that slides across a wide frame before a hard cut.
def green():
    for i in range(90):
        f = np.zeros((720, 1280, 3), np.uint8); f[:] = (20, 190, 60); x = 640 + int(60 * np.sin(i / 10))
        cv2.ellipse(f, (x, 440), (130, 220), 0, 0, 360, (200, 120, 90), -1); cv2.circle(f, (x, 210), 90, (225, 170, 140), -1); yield cv2.GaussianBlur(f, (5, 5), 0)
def disc():
    for i in range(60):
        f = np.zeros((720, 1280, 4), np.uint8); f[..., :3] = (230, 60, 40); cv2.circle(f, (300 + i * 8, 360), 120, (230, 60, 40, 255), -1); yield f
def portrait():
    import skimage.data
    face = cv2.resize(skimage.data.astronaut(), (720, 720))
    for i in range(240):
        f = np.zeros((1080, 1920, 3), np.uint8); f[:] = (70, 80, 95) if i < 150 else (160, 150, 120); x = int(100 + 1100 * (0.5 - 0.5 * np.cos(i / 239 * np.pi))) if i < 150 else 60
        f[360:1080, x:x + 720] = face; yield f
if need('m', 'green.mp4'): write('m/green.mp4', 1280, 720, '30', green(), V709 + X264)
if need('m', 'alpha.mov'): write('m/alpha.mov', 1280, 720, '30', disc(), ['-c:v', 'prores_ks', '-profile:v', '4', '-pix_fmt', 'yuva444p10le'], alpha=True)
if need('m', 'person.mp4'): write('m/person.mp4', 1920, 1080, '30', portrait(), V709 + ['-c:v', 'libx264', '-preset', 'veryfast', '-crf', '16', '-pix_fmt', 'yuv420p', *BT709], V)

# Drawn landscapes: sharp 4K for the quality tests, HD for the pictures in the guide.
SCENE = os.path.join(DL, 'scene')
def scene(n, frames, w, h, fps, *args):
    if not os.path.exists(SCENE): sh('gcc', '-O3', '-ffast-math', '-w', '-o', SCENE, os.path.join(HERE, 'scene.c'), '-lm')
    p = subprocess.Popen([SCENE, str(n), str(frames), str(w), str(h)], stdout=subprocess.PIPE)
    sh('ffmpeg', '-v', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s', f'{w}x{h}', '-r', fps, '-i', '-', *args, stdin=p.stdout)
for n, k in (('city', 2), ('mtn', 1)):
    if need('q', n + '-4k.mp4'): scene(k, 24, 3840, 2160, '24', *V709, '-c:v', 'libx264', '-preset', 'veryfast', '-crf', '6', '-pix_fmt', 'yuv420p', *BT709, at('q', n + '-4k.mp4'))
    if need('q', n + '-hd.mp4'): ff('-i', at('q', n + '-4k.mp4'), '-vf', 'scale=1920:1080:flags=lanczos', '-c:v', 'libx264', '-preset', 'veryfast', '-crf', '6', '-pix_fmt', 'yuv420p', *BT709, at('q', n + '-hd.mp4'))
if need('q', 'grad10.mp4'): ff('-f', 'lavfi', '-i', 'color=black:s=1920x1080:r=24:d=1,format=yuv420p10le,geq=lum=200+X/W*200:cb=512:cr=512', '-c:v', 'libx265', '-preset', 'fast', '-crf', '4', '-pix_fmt', 'yuv420p10le', '-tag:v', 'hvc1', '-x265-params', 'log-level=error', *BT709, at('q', 'grad10.mp4'))
HD = [*V709, '-c:v', 'libx264', '-preset', 'veryfast', '-crf', '16', '-pix_fmt', 'yuv420p', *BT709]
for n, k, sec in (('Coast', 0, 8), ('Mountains', 1, 7), ('City', 2, 7), ('Road', 3, 8)):
    if need('demo', n + '.mp4'): scene(k, sec * 30, 1920, 1080, '30', *HD, at('demo', n + '.mp4'))
if need('demo', 'Narration.wav'): shutil.copy(V, at('demo', 'Narration.wav'))
for n in ('Music.m4a', 'Balloon green screen.png'):
    if need('demo', n): shutil.copy(sample(n), at('demo', n))
for n, k in (('CamA', 1), ('CamB', 2)):
    if need('demo', n + '.mp4'): scene(k, 600, 1920, 1080, '30', '-i', V, '-map', '0:v', '-map', '1:a', *HD, '-c:a', 'aac', '-shortest', at('demo', n + '.mp4'))
if need('demo', 'Vertical.png'): ff('-i', at('demo', 'Mountains.mp4'), '-vf', 'crop=608:1080:962:0', '-frames:v', '1', at('demo', 'Vertical.png'))
if need('demo', 'Balloon.mp4'):
    ff('-i', at('demo', 'Mountains.mp4'), '-loop', '1', '-i', at('demo', 'Balloon green screen.png'), '-filter_complex', "[1]crop=540:800:1060:150,colorkey=0x00B840:0.28:0.06,scale=iw*0.704:-1[b];[0][b]overlay=653+70*t:'175+28*sin(1.12*t+1.12)':shortest=1,trim=0:4", *HD[2:], at('demo', 'Balloon.mp4'))

# Real footage for magic select and erase: clips from the SA-V set that come with EdgeTAM (CC BY 4.0).
CLIPS = {'juggle': ('05_default_juggle', 2.4), 'cricket': ('15_cricket', 2.4), 'dogs': ('18_threedogs', 2)}
if any(need('v', n + '.mp4') for n in CLIPS):
    d = os.environ.get('EDGETAM') or at('edgetam')
    if not os.path.exists(os.path.join(d, 'examples')):
        sh('git', 'init', '-q', d); sh('git', '-C', d, 'fetch', '-q', '--depth', '1', 'https://github.com/facebookresearch/EdgeTAM', EDGETAM); sh('git', '-C', d, 'checkout', '-q', 'FETCH_HEAD')
    for n, (f, sec) in CLIPS.items(): ff('-i', os.path.join(d, 'examples', f + '.mp4'), '-t', sec, '-c:v', 'libx264', '-crf', '12', at('v', n + '.mp4'))

# What version 1.1 (then called Reelwright) left behind on a real computer, for the upgrade test.
if need('from-1.1', 'settings.json'):
    for d, _, fs in os.walk(sample('from-1.1')):
        t = at('from-1.1', os.path.relpath(d, sample('from-1.1'))); os.makedirs(t, exist_ok=True)
        for f in fs:
            b = open(os.path.join(d, f), 'rb').read(); open(os.path.join(t, f), 'wb').write(b if f.endswith('.mp4') else b.replace(b'{TEST}', OUT.replace('\\', '/').encode()))
print('Test media is ready in', OUT)
