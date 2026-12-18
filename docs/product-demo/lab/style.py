# SPDX-License-Identifier: GPL-3.0-only
from take import *
key("Escape");sleep(.4);move(670,298)
def run_take():
    def tap(a,b,p=.53):
        x('mousemove',a*2,b*2,'click',1)
        sleep(p)
    move(790,194,.62)
    tap(791,194,.41)
    tap(812,194,.45)
    tap(853,194,.53)
    tap(918,152,.35)
    tap(799,234,.86)
    tap(179,105,.77)
    tap(181,159,.75)
    tap(161,235,.73)
    tap(189,262,.75)
    tap(173,78,.6)
    tap(811,194,.52)
    tap(918,152,.33)
    tap(801,208,.72)
    tap(772,194,.52)
    tap(44,55,1.1)
record('style',run_take)
