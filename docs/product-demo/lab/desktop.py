# SPDX-License-Identifier: GPL-3.0-only
from take import *
click(726,237); key('ctrl+l'); sleep(.4);cmd('cat config/application.yaml',90);cmd('ls -1 releases',90);key('ctrl+shift+h');sleep(.65);move(470,248)
def run_take():
    sleep(.45)
    click(488,397,.74)
    sleep(1.3)
    move(700,190,.63)
    sleep(.32)
    x("mousedown",1)
    move(737,160,.82)
    x("mouseup",1)
    sleep(1.2)
    click(196,16,.85)
    move(487,330,.52)
    sleep(2.4)
record('desktop',run_take)
