# SPDX-License-Identifier: GPL-3.0-only
"""Isolated inventory staging only. No imports, connections or speed claims."""
import sqlite3,json,os,time,subprocess,sys
from take import record,key
assert os.uname().nodename=='inventory' and not os.path.exists('/sys/class/net/eth0')
path='/home/operator/scale/shellglow.db'
groups=['Production','Development','Infrastructure','Monitoring','Workstations']
names=['web','build','gateway','monitor','workstation']
tags=['api','ci','edge','metrics','desktop']
db=sqlite3.connect(path)
def put(kind, ident, **fields):
    db.execute('insert or ignore into item values(?,?,?)',(kind,ident,json.dumps(dict(id=ident,**fields))))
def level(counts):
    for i, size in enumerate(counts):
        put('group',groups[i],name=groups[i])
        for n in range(done[i]+1,size+1):
            ident=f'{names[i]}-{n:04}'
            put('host',ident,label=ident,address=ident+'.example.net',group=groups[i],protocol='rdp' if i==4 else 'ssh',tags=[tags[i]],options={'username':'ops'},os='windows' if i==4 else 'debian')
        done[i]=size
    db.commit()
if sys.argv[1]=='seed':
    db.executescript('CREATE TABLE item (kind TEXT NOT NULL,id TEXT NOT NULL,json TEXT NOT NULL, PRIMARY KEY(kind,id)) WITHOUT ROWID; CREATE TABLE setting (key TEXT PRIMARY KEY,json TEXT NOT NULL) WITHOUT ROWID;')
    for k,v in {'ui.theme':'dark','hosts.check_reachability':False,'updates.enabled':False}.items():
        db.execute('insert into setting values(?,?)',(k,json.dumps(v)))
    done=[0]*5
    level([2,1])
else:
    done=[2,1,0,0,0]
    def animate():
        time.sleep(.45)
        for sizes in [[3,2],[5,4,2],[9,6,4],[12,9,7,3],[16,12,10,7,5]]+[[v]*5 for v in [20,32,50,80,120,180,260,350,460,590,730,880,1020,1150,1250,1320,1370,1390,1400]]:
            t=time.monotonic()
            level(sizes)
            key('ctrl+shift+h')
            time.sleep(max(.03,(.26 if len(sizes)<5 else .155)-(time.monotonic()-t)))
        time.sleep(2.2)
    record('inventory',animate)
    print(db.execute("select json_extract(json,'$.group'),count(*) from item where kind='host' group by 1").fetchall())

