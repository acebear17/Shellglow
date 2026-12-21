-- SPDX-License-Identifier: GPL-3.0-only
-- Synthetic AI access settings as v0.3.1 (the last version before autonomy profiles) wrote them. Applied on top
-- of profile-v0.2.0.sql, whose hosts "one" (in group "child" of "parent") and "two" the rules are about; the
-- SQLite schema is the same. Everything is made up: the key fingerprints open nothing.
INSERT INTO setting VALUES
('ai_access.enabled','true'),
('ai_access.max_mode','"allow"'),
('ai.turned_on','1765000000'),
('ai.grants','[{"id":"g-read","scope":{"kind":"all"},"tools":["list_hosts","list_sessions","read_terminal","list_files","read_file"],"mode":"allow","command_allow":[],"command_deny":[],"path_allow":[],"path_deny":[],"expires_at":null,"programs":[]},{"id":"g-one","scope":{"kind":"host","id":"one"},"tools":["run_command"],"mode":"allow","command_allow":["uptime","df( -h)?"],"command_deny":[],"path_allow":[],"path_deny":[],"expires_at":null,"programs":["claude"]},{"id":"g-eu","scope":{"kind":"group","id":"parent"},"tools":["send_input","write_file"],"mode":"ask_once","command_allow":[],"command_deny":["shutdown"],"path_allow":[],"path_deny":[],"expires_at":null,"programs":[]},{"id":"g-two","scope":{"kind":"host","id":"two"},"tools":["write_file","delete_file"],"mode":"ask","command_allow":[],"command_deny":[],"path_allow":["/srv/app"],"path_deny":["/srv/app/secrets"],"expires_at":null,"programs":[]},{"id":"g-old","scope":{"kind":"host","id":"two"},"tools":["run_command"],"mode":"allow","command_allow":[],"command_deny":[],"path_allow":[],"path_deny":[],"expires_at":1700000000,"programs":[]}]'),
('ai.programs','[{"id":"claude","name":"Claude Code","key_hash":"3f1c9a2be7d04c55a8b6f0e1d2c3b4a5968778695a4b3c2d1e0f9a8b7c6d5e4f","connected_at":1764000000},{"id":"codex","name":"Codex","key_hash":"a0b1c2d3e4f5061728394a5b6c7d8e9f00112233445566778899aabbccddeeff","connected_at":1764100000}]'),
('ai.standing','[{"id":"s1","program":"claude","host":"one","tool":"send_input","command":"sudo systemctl restart app","made_at":1764200000}]');
