# SPDX-License-Identifier: GPL-3.0-only
from take import *

def run_take():
    def tap(a,b,p=.53):
        x('mousemove',a*2,b*2,'click',1)
        sleep(p)
    tap(791,194,.37)
    tap(812,194,.4)
    tap(853,194,.58)
    tap(918,152,.32)
    tap(799,234,.72)
    tap(179,105,.72)
    tap(181,159,.75)
    tap(161,235,.4)
    x("mousemove",1246,814,"click","--repeat",4,"--delay",75,5)
    sleep(.52)
    tap(189,262,.75)
    tap(173,78,.6)
    tap(811,194,.52)
    tap(918,152,.35)
    tap(801,208,.72)
    tap(772,194,.52)
    tap(45,85,1.3)
record('palette',run_take)
