# SPDX-License-Identifier: GPL-3.0-only
"""Check a silent Phase A delivery with ffmpeg and ffprobe on PATH."""
import json,subprocess as sp,sys
def output(*args):
    return sp.check_output(args, text=True)
path=sys.argv[1]
metadata=json.loads(output('ffprobe','-v','error','-show_streams','-show_format','-of','json',path))
video,=metadata['streams']
keys='codec_name width height pix_fmt avg_frame_rate nb_frames color_space field_order'.split()
print({k:video[k] for k in keys},metadata['format']['size'],'bytes')
assert [str(video[k]) for k in keys]==['h264','1920','1080','yuv420p','60/1','4410','bt709','progressive']
pts=sorted(float(i) for i in output('ffprobe','-v','error','-show_entries','packet=pts_time','-of','csv=p=0',path).splitlines() if i.strip())
assert len(pts)==4410 and all(abs(t-i/60)<.00001 for i,t in enumerate(pts))
test=sp.run(['ffmpeg','-hide_banner','-nostats','-xerror','-i',path,'-vf','blackdetect=d=0.01:pix_th=0.04:pic_th=0.98','-f','null','-'],capture_output=True,check=True)
assert b'black_start' not in test.stderr
pixels=sp.check_output(['ffmpeg','-loglevel','error','-ss','69.5','-i',path,'-vf','crop=18:6:972:346,scale=1:1,format=gray','-f','rawvideo','-'])
states=[p>128 for p in pixels]
changes=[(i,x) for i,x in enumerate(states) if i==0 or states[i-1]!=x]
print('End card cursor changes (frame, visible)',changes)
assert len(states)==240 and len(changes)==5 and all(states[150:])
print('Complete decode, presentation times, no black frames, end card OK')

