# SPDX-License-Identifier: GPL-3.0-only
import sqlite3,json
db=sqlite3.connect('/home/operator/demo/shellglow.db')
for protocol,label in [('vnc','workstation-01'),('rdp','workstation-02')]:
    host=dict(id=label,label=label,address='127.0.0.1',protocol=protocol,group='Workstations',tags=['desktop'],options=dict(username='operator',jump=['web-01'] if protocol=='vnc' else []))
    db.execute("insert or replace into item values('host',?,?)",(label,json.dumps(host)))
db.commit()
