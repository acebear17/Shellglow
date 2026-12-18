# SPDX-License-Identifier: GPL-3.0-only
from take import *

def run_take():
    click(298,193)
    move(510,290,.3)
    cmd("requests",90)
    sleep(.8)
    cmd("ls -lh releases",75)
    sleep(.8)
    click(690,254)
    move(905,392,.35)
    cmd("cat config/application.yaml",72)
    sleep(.7)
    cmd("df -h .",86)
    sleep(1)
    cmd("ls -lh config",76)
    sleep(.75)
record('terminals',run_take)
