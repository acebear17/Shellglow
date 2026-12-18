# SPDX-License-Identifier: GPL-3.0-only
from take import *

def run_take():
    def split(a,b,d,pause):
        x('mousemove',a*2,b*2,'click','1')
        sleep(.055)
        key('ctrl+shift+'+d)
        sleep(pause)
    sleep(.32)
    split(420,215,'d',.72)
    split(738,216,'e',.38)
    split(333,245,'e',.39)
    for i in range(3):key('ctrl+minus');sleep(.115)
    for y in [185,395]:
        for a in [338,728]: split(a,y,'d',.225)
    for i in range(3):key('ctrl+minus');sleep(.1)
    for y in [186,398]:
        for a in [236,433,637,858]:split(a,y,'e',.19)
    sleep(2.4)
record('wall',run_take)
