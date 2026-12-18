# SPDX-License-Identifier: GPL-3.0-only
from take import *
key("ctrl+l");sleep(.4);click(323,185);key("ctrl+l");sleep(.4);move(391,309)
def run_take():
    cmd("requests",90)
    sleep(.8)
    cmd("ls -1 releases",85)
    sleep(.55)
    click(690,254)
    move(898,401,.4)
    cmd("cat config/application.yaml",69)
    sleep(.68)
    cmd("du -sh releases",74)
    sleep(.7)
    cmd("ls -1 config",74)
    sleep(3.9)
record('logs',run_take)
