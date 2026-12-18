# SPDX-License-Identifier: GPL-3.0-only
from take import *

def run_take():
    sleep(.35)
    click(491,394,.65)
    sleep(1.3)
    move(341,267,.6)
    sleep(.8)
record('vnc',run_take)
