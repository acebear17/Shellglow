# SPDX-License-Identifier: GPL-3.0-only
import json,sqlite3
db=sqlite3.connect('/home/operator/demo/shellglow.db')
db.executescript('CREATE TABLE item (kind TEXT NOT NULL,id TEXT NOT NULL,json TEXT NOT NULL, PRIMARY KEY(kind,id)) WITHOUT ROWID; CREATE TABLE setting (key TEXT PRIMARY KEY,json TEXT NOT NULL) WITHOUT ROWID;')
def put(kind, key, **data):
    db.execute('insert into item values(?,?,?)',(kind,key,json.dumps(dict(id=key,**data))))
for g in ['Production','Development','Infrastructure','Workstations']:
    put('group',g,name=g)
for n,label,g,tag in [(11,'web-01','Production','api'),(12,'web-02','Production','api'),(10,'gateway-01','Infrastructure','edge'),(21,'development-01','Development','staging'),(22,'storage-01','Infrastructure','backup'),(23,'database-01','Production','postgres'),(24,'monitor-01','Infrastructure','metrics'),(25,'workstation-01','Workstations','desktop')]:
    put('host',label,label=label,address='127.0.0.'+str(n) if n<20 else '192.0.2.'+str(n),protocol='vnc' if n==25 else 'ssh',group=g,tags=[tag],favorite=n<20,os='debian',options={'username':'deploy'})
put('snippet','disk',label='Check disk space',script='df -h /srv/orbit',tags=['health'])
put('snippet','recent',label='Recent requests',script='tail -n 6 logs/access.log',tags=['logs'])
for k,v in {'ui.theme':'dark','terminal.font_size':16,'updates.enabled':False}.items():
    db.execute('insert into setting values(?,?)',(k,json.dumps(v)))
db.commit()

