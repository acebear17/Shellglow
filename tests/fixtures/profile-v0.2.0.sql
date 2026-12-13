-- SPDX-License-Identifier: GPL-3.0-only
-- Synthetic v0.2.0 profile (b7cd5a8). SQLite schema version 1, with a host-specific highlighting profile.
PRAGMA user_version = 1;
CREATE TABLE item (kind TEXT NOT NULL, id TEXT NOT NULL, json TEXT NOT NULL, PRIMARY KEY (kind,id)) WITHOUT ROWID;
CREATE TABLE setting (key TEXT PRIMARY KEY, json TEXT NOT NULL) WITHOUT ROWID;
INSERT INTO item VALUES
('highlight_profile','custom-tickets','{"id":"custom-tickets","name":"Chamados","rules":[{"name":"ticket","pattern":"INC[0-9]+","bold":true}]}'),
('group','parent','{"id":"parent","name":"Europa","options":{"port":2222}}'),
('group','child','{"id":"child","name":"Porto","parent":"parent"}'),
('host','one','{"id":"one","label":"Ação 東京","address":"one.invalid","group":"child","tags":["produção"],"favorite":true,"options":{"password":"vault:shared","startup_snippet":"setup","startup_macro":"wait","highlight":"custom-tickets"}}'),
('host','two','{"id":"two","address":"two.invalid","options":{"password":"vault:shared"}}'),
('snippet','setup','{"id":"setup","label":"Setup","script":"pwd","targets":["one","two"]}'),
('macro','wait','{"id":"wait","steps":[{"do":"wait","ms":250}]}'),
('workspace','last','{"id":"last","tabs":[{"title":"Porto","color":"teal","pinned":true,"layout":{"kind":"pane","id":"p"},"panes":[{"id":"p","host":"one","folder":"/srv/ação"}]}]}'),
('visit','v','{"id":"v","title":"Local","at":42,"shell":"C:\\Tools\\shell.exe"}');
INSERT INTO setting VALUES ('keyboard.shortcuts','["app.palette=Ctrl+Shift+P"]'),('ssh.keepalive_secs','42');
