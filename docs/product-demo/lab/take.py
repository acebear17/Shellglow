# SPDX-License-Identifier: GPL-3.0-only
from subprocess import run,Popen,PIPE
from time import sleep,monotonic
import sys,math
def x(*args):
    return run(['xdotool',*map(str,args)],check=True,stdout=PIPE).stdout.decode()
def key(k): x('key','--clearmodifiers',k)
def move(a,b,s=.46):
    p=x('getmouselocation','--shell').splitlines()
    u,v=[int(i.split('=')[1]) for i in p[:2]]
    t=monotonic()
    while True:
        r=min(1,(monotonic()-t)/s)
        w=r*r*(3-2*r)
        x('mousemove',round(u+(a*2-u)*w),round(v+(b*2-v)*w))
        if r==1: break
        sleep(.009)
def click(a,b,s=.42):
    move(a,b,s)
    sleep(.13)
    x('click',1)
    sleep(.32)
def typein(t,delay=43): x('type','--delay',delay,'--',t)
def cmd(t,delay=43):
    typein(t,delay)
    sleep(.12)
    key('Return')
    sleep(.48)
def record(name,actions):
    f=open('/tmp/'+name+'.log','w')
    p=Popen(['ffmpeg','-hide_banner','-y','-f','x11grab','-draw_mouse','0' if name.startswith(('wall','palette','inventory')) else '1','-framerate','60','-video_size','1920x1080','-i',':88','-an','-c:v','libx264','-threads','4','-preset','ultrafast','-crf','12','-vf','scale=out_color_matrix=bt709,format=yuv420p','-fps_mode','vfr','-colorspace','bt709','-color_primaries','bt709','-color_trc','bt709','/tmp/'+name+'.mp4'],stdin=PIPE,stderr=f)
    sleep(1.25)
    try: actions(); sleep(1.4)
    finally:
        p.communicate(b'q')
        f.close()
    assert p.returncode==0

