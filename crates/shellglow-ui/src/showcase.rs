// SPDX-License-Identifier: GPL-3.0-only
//! The pictures in the README: a made-up company's servers, terminals, a remote desktop and files. Nothing here
//! is real, and nothing connects anywhere. Chosen with `SHELLGLOW_DEMO_PAGE` (`hero`, `show-...`).

use crate::ui::Ui;
use shellglow_core::desktop::Frame;
use shellglow_core::fs::{BoxFuture, Entry, EntryKind, FileSystem};
use shellglow_core::model::{Group, Host, Id, Options, Protocol};
use shellglow_core::session::replay;
use shellglow_core::workspace::{Node, Split};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Set while one of these pictures is taken: this computer's own shells and WSL systems are left out.
pub static ON: AtomicBool = AtomicBool::new(false);

/// Whether a page is one of these pictures.
pub fn is_showcase(page: &str) -> bool {
    page == "hero" || page.starts_with("show-")
}

// Fictional btop-style output and deployment log for the three-pane README hero.
const MONITOR: &str = "\x1b[?25l\x1b[38;5;61m╭─\x1b[0m\x1b[38;5;255m cpu \x1b[0m\x1b[38;5;61m───────────────────────────────\x1b[0m\x1b[38;5;81m api-prod-01  ·  8 vCPU \x1b[0m\x1b[38;5;61m─╮\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;183m                                             ▁▂▁             \x1b[0m \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;116m          ▃▅▆▄▁                 ▁▂       ▁▄▆▇███▄            \x1b[0m \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;80m        ▄▇█████▇▅▁           ▁▂▄███▅▄   ▄█████████▁          \x1b[0m \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;38m▆▆▅▇▅▆▇▇██████████▆▅▇▅▆▆▄▆▄▆▆████████▇█████████████▇▇▆▇▇▆▅▅▆▆\x1b[0m \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m CPU \x1b[38;5;81m━━━━━━━━━━\x1b[0m\x1b[38;5;60m━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\x1b[0m  \x1b[38;5;255m23%\x1b[0m  2.8 GHz  \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m C0 \x1b[38;5;141m━━━━━━\x1b[0m\x1b[38;5;60m━━━━━━━━━━━━━\x1b[0m 31%       C4 \x1b[38;5;81m━━━\x1b[0m\x1b[38;5;60m━━━━━━━━━━━━━━━━\x1b[0m 16%   \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m C1 \x1b[38;5;81m━━━━━\x1b[0m\x1b[38;5;60m━━━━━━━━━━━━━━\x1b[0m 24%       C5 \x1b[38;5;81m━━━━\x1b[0m\x1b[38;5;60m━━━━━━━━━━━━━━━\x1b[0m 21%   \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m C2 \x1b[38;5;81m━━━━\x1b[0m\x1b[38;5;60m━━━━━━━━━━━━━━━\x1b[0m 18%       C6 \x1b[38;5;141m━━━━━━━\x1b[0m\x1b[38;5;60m━━━━━━━━━━━━\x1b[0m 33%   \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m C3 \x1b[38;5;141m━━━━━━\x1b[0m\x1b[38;5;60m━━━━━━━━━━━━━\x1b[0m 29%       C7 \x1b[38;5;81m━━\x1b[0m\x1b[38;5;60m━━━━━━━━━━━━━━━━━\x1b[0m 12%   \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;244mLoad average\x1b[0m  1.86  1.72  1.45          \x1b[38;5;244mUptime\x1b[0m  41d 07:25     \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m╰───────────────────────────────────────────────────────────────╯\x1b[0m\r\n\
\x1b[38;5;61m╭─\x1b[0m\x1b[38;5;255m mem \x1b[0m\x1b[38;5;61m───────────────────────────────────────────────\x1b[0m\x1b[38;5;81m 32 GiB \x1b[0m\x1b[38;5;61m─╮\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m Used   \x1b[38;5;141m━━━━━━━━━━━━\x1b[0m\x1b[38;5;60m━━━━━━━━━━━━━━━━━━━━━\x1b[0m   36%     11.4 GiB   \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m Cache  \x1b[38;5;81m━━━━━━━\x1b[0m\x1b[38;5;60m━━━━━━━━━━━━━━━━━━━━━━━━━━\x1b[0m   21%      6.7 GiB   \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m /srv   \x1b[38;5;215m━━━━━━━━━━━━━━━━━━━━\x1b[0m\x1b[38;5;60m━━━━━━━━━━━━━\x1b[0m   61%      305 GiB   \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m╰───────────────────────────────────────────────────────────────╯\x1b[0m\r\n\
\x1b[38;5;61m╭─\x1b[0m\x1b[38;5;255m net \x1b[0m\x1b[38;5;61m─────────────────────────────────────────────────\x1b[0m\x1b[38;5;81m eth0 \x1b[0m\x1b[38;5;61m─╮\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;81m↓  4.2 MiB/s   ▂▃▁▂▅▃▂▂▃▆█▅▃▂▃▅▇▆▃▂▁▂▃▅▃▂▃▆▇▅▂▁▂▁▂▃▅▇▃▂▃▂▁\x1b[0m    \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;141m↑  9.8 MiB/s   ▁▂▁▂▃▂▃▆▅▃▅▆▃▂▃▅█▇▅▂▃▅▇▆▅▇▃▂▃▅▇█▇▆▃▂▁▂▃▅▃▂▃\x1b[0m    \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m╰───────────────────────────────────────────────────────────────╯\x1b[0m\r\n\
\x1b[38;5;61m╭─\x1b[0m\x1b[38;5;255m proc \x1b[0m\x1b[38;5;61m───────────────────────────────────────\x1b[0m\x1b[38;5;81m 238 processes \x1b[0m\x1b[38;5;61m─╮\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;244m   PID  Program            User       Threads    Mem    CPU%\x1b[0m  \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;244m 18242\x1b[0m  \x1b[38;5;81morbit-api          \x1b[0mdeploy          18\x1b[38;5;141m    824M\x1b[0m\x1b[38;5;114m     8.6\x1b[0m \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;244m 18125\x1b[0m  \x1b[38;5;81morbit-worker       \x1b[0mdeploy          12\x1b[38;5;141m    391M\x1b[0m\x1b[38;5;114m     5.2\x1b[0m \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;244m  1234\x1b[0m  \x1b[38;5;81mpostgres           \x1b[0mpostgres         1\x1b[38;5;141m    236M\x1b[0m\x1b[38;5;114m     3.1\x1b[0m \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;244m  1421\x1b[0m  \x1b[38;5;81mredis-server       \x1b[0mredis            6\x1b[38;5;141m    128M\x1b[0m\x1b[38;5;114m     2.3\x1b[0m \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;244m  1320\x1b[0m  \x1b[38;5;81mnginx              \x1b[0mwww-data         1\x1b[38;5;141m     64M\x1b[0m\x1b[38;5;114m     1.2\x1b[0m \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;244m  1021\x1b[0m  \x1b[38;5;81mdockerd            \x1b[0mroot            24\x1b[38;5;141m    172M\x1b[0m\x1b[38;5;114m     0.9\x1b[0m \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;244m 19222\x1b[0m  \x1b[38;5;81mbtop               \x1b[0mdeploy           3\x1b[38;5;141m     12M\x1b[0m\x1b[38;5;114m     0.6\x1b[0m \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m│\x1b[0m \x1b[38;5;244m   870\x1b[0m  \x1b[38;5;81mcontainerd         \x1b[0mroot            15\x1b[38;5;141m     56M\x1b[0m\x1b[38;5;114m     0.4\x1b[0m \x1b[38;5;61m│\x1b[0m\r\n\
\x1b[38;5;61m╰───────────────────────────────────────────────────────────────╯\x1b[0m";

const DEPLOY: &str = "\x1b[?25l\x1b[38;5;80mrunner@ci-runner-02\x1b[0m:\x1b[38;5;141m~/orbit\x1b[0m$ ./deploy production 2.15.0\r\n\
\r\n\
\x1b[38;5;255m  Orbit  /  production\x1b[0m     \x1b[38;5;244m2.14.3  →  \x1b[0m\x1b[38;5;81m2.15.0\x1b[0m     \x1b[38;5;141meu-west-1\x1b[0m\r\n\
\r\n\
  \x1b[38;5;244m09:42:01\x1b[0m   \x1b[38;5;114m✓\x1b[0m  Verify release        \x1b[38;5;117msignature valid\x1b[0m\r\n\
  \x1b[38;5;244m09:42:03\x1b[0m   \x1b[38;5;114m✓\x1b[0m  Pull images           \x1b[38;5;117mapi, worker\x1b[0m\r\n\
  \x1b[38;5;244m09:42:09\x1b[0m   \x1b[38;5;114m✓\x1b[0m  Run migrations        \x1b[38;5;117mschema up to date\x1b[0m\r\n\
  \x1b[38;5;244m09:42:12\x1b[0m   \x1b[38;5;114m✓\x1b[0m  Start containers      \x1b[38;5;117m4 of 4 ready\x1b[0m\r\n\
  \x1b[38;5;244m09:42:18\x1b[0m   \x1b[38;5;114m✓\x1b[0m  Check health          \x1b[38;5;117mGET /health  200 OK\x1b[0m\r\n\
  \x1b[38;5;244m09:42:20\x1b[0m   \x1b[38;5;114m✓\x1b[0m  Switch traffic        \x1b[38;5;117m100% on v2.15.0\x1b[0m\r\n\
\r\n\
  \x1b[38;5;114m●  Deployment complete\x1b[0m\x1b[38;5;244m   19s elapsed\x1b[0m";

const API: &str = "\x1b[38;5;80m●\x1b[0m \x1b[1mapi-prod-01\x1b[0m  Ubuntu 24.04 LTS · 8 vCPU · 32 GB · eu-west\r\n\r\n\
\x1b[38;5;80mdeploy@api-prod-01\x1b[0m:\x1b[38;5;141m~/orbit\x1b[0m$ docker compose ps\r\n\
\x1b[1mNAME             IMAGE                 STATUS        PORTS\x1b[0m\r\n\
orbit-api-1      orbit/api:2.14.3      \x1b[32mUp 6 days\x1b[0m     8080/tcp\r\n\
orbit-worker-1   orbit/worker:2.14.3   \x1b[32mUp 6 days\x1b[0m\r\n\
orbit-worker-2   orbit/worker:2.14.3   \x1b[32mUp 6 days\x1b[0m\r\n\
redis            redis:7.4-alpine      \x1b[32mUp 6 days\x1b[0m     6379/tcp\r\n\
\x1b[38;5;80mdeploy@api-prod-01\x1b[0m:\x1b[38;5;141m~/orbit\x1b[0m$ docker compose logs -n 7 api\r\n\
\x1b[2mapi-1\x1b[0m  09:41:02 \x1b[32mINFO\x1b[0m  GET  /v2/orders        200  12 ms\r\n\
\x1b[2mapi-1\x1b[0m  09:41:02 \x1b[32mINFO\x1b[0m  GET  /v2/orders/8812   200   4 ms\r\n\
\x1b[2mapi-1\x1b[0m  09:41:03 \x1b[32mINFO\x1b[0m  POST /v2/checkout      201  38 ms\r\n\
\x1b[2mapi-1\x1b[0m  09:41:05 \x1b[33mWARN\x1b[0m  slow query on orders_by_customer (412 ms)\r\n\
\x1b[2mapi-1\x1b[0m  09:41:06 \x1b[32mINFO\x1b[0m  GET  /v2/health        200   1 ms\r\n\
\x1b[2mapi-1\x1b[0m  09:41:09 \x1b[32mINFO\x1b[0m  PUT  /v2/carts/5531    200   9 ms\r\n\
\x1b[2mapi-1\x1b[0m  09:41:11 \x1b[32mINFO\x1b[0m  GET  /v2/orders        200  11 ms\r\n\
\x1b[38;5;80mdeploy@api-prod-01\x1b[0m:\x1b[38;5;141m~/orbit\x1b[0m$ ";

const DB: &str = "\x1b[38;5;80mpostgres@db-primary\x1b[0m:\x1b[38;5;141m~\x1b[0m$ psql -c \"TABLE replication_status;\"\r\n\
 client_addr |   state   | sync_state |   replay_lag\r\n\
-------------+-----------+------------+-----------------\r\n\
 10.40.2.12  | \x1b[32mstreaming\x1b[0m | sync       | 00:00:00.000412\r\n\
 10.40.2.13  | \x1b[32mstreaming\x1b[0m | async      | 00:00:00.001930\r\n\
(2 rows)\r\n\r\n\
\x1b[38;5;80mpostgres@db-primary\x1b[0m:\x1b[38;5;141m~\x1b[0m$ df -h /var/lib/postgresql\r\n\
Filesystem      Size  Used Avail Use% Mounted on\r\n\
/dev/nvme1n1    500G  212G  288G  43% /var/lib/postgresql\r\n\
\x1b[38;5;80mpostgres@db-primary\x1b[0m:\x1b[38;5;141m~\x1b[0m$ ";

const CI: &str = "\x1b[38;5;80mrunner@ci-runner-02\x1b[0m:\x1b[38;5;141m~\x1b[0m$ systemctl status ci-runner --no-pager\r\n\
\x1b[32m●\x1b[0m ci-runner.service - Build runner\r\n     Active: \x1b[32mactive (running)\x1b[0m since Mon 2026-12-14 07:02:11 UTC\r\n\
\x1b[38;5;80mrunner@ci-runner-02\x1b[0m:\x1b[38;5;141m~\x1b[0m$ tail -n 8 builds/orbit-2.15.0.log\r\n\
[1/6] cargo fmt --check                     \x1b[32mok\x1b[0m   0.8 s\r\n\
[2/6] cargo clippy -- -D warnings           \x1b[32mok\x1b[0m  41.2 s\r\n\
[3/6] cargo test --workspace                \x1b[32mok\x1b[0m  1 m 52 s  (1,284 passed)\r\n\
[4/6] build orbit/api:2.15.0                \x1b[32mok\x1b[0m  2 m 07 s\r\n\
[5/6] build orbit/worker:2.15.0             \x1b[32mok\x1b[0m  1 m 31 s\r\n\
[6/6] push to registry.example.net          \x1b[33mrunning\x1b[0m\r\n\
\x1b[38;5;80mrunner@ci-runner-02\x1b[0m:\x1b[38;5;141m~\x1b[0m$ ";

const PVE: &str = "\x1b[38;5;80mroot@pve-01\x1b[0m:\x1b[38;5;141m~\x1b[0m# qm list\r\n\
      VMID NAME                 STATUS     MEM(MB)    BOOTDISK(GB) PID\r\n\
       101 home-assistant       \x1b[32mrunning\x1b[0m    4096              32.00 1422\r\n\
       102 media                \x1b[32mrunning\x1b[0m    8192             120.00 1561\r\n\
       103 k3s-node-1           \x1b[32mrunning\x1b[0m    6144              64.00 1689\r\n\
       104 sandbox              stopped    2048              16.00 0\r\n\
\x1b[38;5;80mroot@pve-01\x1b[0m:\x1b[38;5;141m~\x1b[0m# ";

type Made =
    (&'static str, &'static str, Protocol, usize, &'static [&'static str], &'static str, &'static str);

/// The made-up company's hosts: label, address, protocol, group, tags, colour and user.
const HOSTS: [Made; 16] = [
    ("api-prod-01", "10.40.1.11", Protocol::Ssh, 0, &["api", "eu-west"], "teal", "deploy"),
    ("api-prod-02", "10.40.1.12", Protocol::Ssh, 0, &["api", "eu-west"], "teal", "deploy"),
    ("db-primary", "10.40.2.11", Protocol::Ssh, 0, &["postgres"], "violet", "postgres"),
    ("db-replica-1", "10.40.2.12", Protocol::Ssh, 0, &["postgres"], "violet", "postgres"),
    ("edge-lb-01", "10.40.0.5", Protocol::Ssh, 0, &["haproxy"], "", "ops"),
    ("dev-workstation-31", "10.60.3.20", Protocol::Rdp, 1, &["kde"], "", "dev"),
    ("ci-runner-02", "10.60.0.22", Protocol::Ssh, 1, &["ci"], "", "runner"),
    ("staging-web", "10.60.1.10", Protocol::Ssh, 1, &["staging"], "", "deploy"),
    ("dev-sandbox", "10.60.1.40", Protocol::Ssh, 1, &[], "", "dev"),
    ("build-mac", "10.60.2.15", Protocol::Vnc, 1, &["macos"], "", "dev"),
    ("artifacts", "s3.eu-west.example.net", Protocol::S3, 1, &[], "", "ci"),
    ("pve-01", "192.168.10.2", Protocol::Ssh, 2, &["proxmox"], "amber", "root"),
    ("nas", "192.168.10.5", Protocol::Ssh, 2, &["storage"], "", "admin"),
    ("pihole", "192.168.10.3", Protocol::Ssh, 2, &["dns"], "", "pi"),
    ("home-assistant", "192.168.10.30", Protocol::Ssh, 2, &[], "", "ha"),
    ("core-switch", "192.168.10.1", Protocol::Telnet, 2, &["network"], "", "admin"),
];

/// The made-up company: its groups, and its hosts in them.
fn fill_hosts(ui: &Rc<Ui>) -> BTreeMap<&'static str, Id> {
    let s = &ui.core.store;
    let groups: Vec<Option<Id>> = ["Production", "Development", "Homelab"]
        .into_iter()
        .map(|name| s.put(&Group { name: name.into(), ..Group::default() }).ok())
        .collect();
    let mut ids = BTreeMap::new();
    for (label, address, protocol, group, tags, tone, user) in HOSTS {
        let h = Host {
            label: label.into(),
            address: address.into(),
            protocol,
            group: groups.get(group).cloned().flatten(),
            tags: tags.iter().map(|t| (*t).to_string()).collect(),
            color: tone.into(),
            favorite: matches!(label, "api-prod-01" | "db-primary" | "pve-01"),
            options: Options { username: Some(user.into()), ..Options::default() },
            ..Host::default()
        };
        if let Ok(id) = s.put(&h) {
            ids.insert(label, id);
        }
    }
    ui.refresh_hosts();
    ids
}

/// A terminal that shows what a server once said, in a tab of its own.
fn terminal(ui: &Rc<Ui>, title: &str, text: &str) -> Id {
    let live = ui.core.open_link_as(
        title,
        replay(vec![(0, text.as_bytes().to_vec()), (9_000_000, Vec::new())]),
        (120, 32),
        Protocol::Ssh,
    );
    ui.show_session(&live);
    live.id.clone()
}

/// Puts the content of another tab into the first tab, beside or under the pane `at`.
fn join(ui: &Rc<Ui>, at: &str, other: &str, dir: Split, path: &[u8], ratio: f32) {
    {
        let mut st = ui.state.borrow_mut();
        st.tabs.retain(|t| t.id != other);
        st.tab = 0;
        if let Some(t) = st.tabs.first_mut() {
            t.layout.split(at, other, dir);
            t.layout.set_ratio(path, ratio);
        }
    }
    ui.refresh_tabs();
    ui.refresh_panes();
}

/// A picture of a real desktop with nothing private on it, from `SHELLGLOW_DEMO_DESKTOP` (a PNG): its size,
/// and red, green, blue and alpha for each pixel.
fn desktop_picture() -> Option<(u16, u16, Vec<u8>)> {
    let path = std::env::var_os("SHELLGLOW_DEMO_DESKTOP")?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (u16::try_from(info.width).ok()?, u16::try_from(info.height).ok()?);
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf.get(..info.buffer_size())?.to_vec(),
        png::ColorType::Rgb => buf
            .get(..info.buffer_size())?
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        _ => return None,
    };
    Some((w, h, rgba))
}

/// A remote desktop of a made-up server: the picture in `SHELLGLOW_DEMO_DESKTOP`, or a dashboard drawn here.
fn desktop(ui: &Rc<Ui>, host: Option<&Id>, size: (u16, u16)) -> Option<Id> {
    let d = match desktop_picture() {
        Some((w, h, rgba)) => ui.core.desktop_example(host?, (w, h), |f| {
            if f.rgba.len() == rgba.len() {
                f.rgba.copy_from_slice(&rgba);
            }
        }),
        None => ui.core.desktop_example(host?, size, paint_desktop),
    }
    .ok()?;
    let id = d.id.clone();
    ui.add_content_tab(crate::desk::Desk::new(d));
    Some(id)
}

pub fn stage(ui: &Rc<Ui>, page: &str) {
    ON.store(true, Ordering::Relaxed);
    let ids = fill_hosts(ui);
    let host = |label: &str| ids.get(label);
    match page {
        "hero" | "show-ai" => {
            // Two terminals on the left; a remote desktop over a third terminal on the right; more tabs behind.
            let api = terminal(ui, "api-prod-01", API);
            let db = terminal(ui, "db-primary", DB);
            let win = desktop(ui, host("dev-workstation-31"), (1280, 800));
            let ci = terminal(ui, "ci-runner-02", CI);
            terminal(ui, "pve-01", PVE);
            terminal(ui, "staging-web", CI.replace("runner@ci-runner-02", "deploy@staging-web").as_str());
            if let Some(win) = win {
                {
                    let mut st = ui.state.borrow_mut();
                    st.tabs.retain(|t| t.id != win && t.id != db && t.id != ci);
                    st.tab = 0;
                    if let Some(t) = st.tabs.first_mut() {
                        let rows = |a: &str, b: &str, ratio| Node::Split {
                            dir: Split::Rows,
                            ratio,
                            a: Box::new(Node::pane(a)),
                            b: Box::new(Node::pane(b)),
                        };
                        t.layout = Node::Split {
                            dir: Split::Columns,
                            ratio: 0.5,
                            a: Box::new(rows(&api, &db, 0.6)),
                            b: Box::new(rows(&win, &ci, 0.62)),
                        };
                        t.active = api.clone();
                    }
                }
                ui.refresh_tabs();
                ui.refresh_panes();
            }
            ui.pick_tab(0);
            ui.pick_pane(&api);
            meters();
            if page == "show-ai" {
                ask_ai(ui, host("api-prod-01"));
            }
        }
        "show-hero-b" => {
            ui.set_setting("terminal.font_size", "17");
            let api = terminal(ui, "api-prod-01", MONITOR);
            let desk = desktop(ui, host("dev-workstation-31"), (1280, 800));
            let ci = terminal(ui, "ci-runner-02", DEPLOY);
            terminal(ui, "db-primary", DB);
            terminal(ui, "pve-01", PVE);
            terminal(ui, "staging-web", API.replace("api-prod-01", "staging-web").as_str());
            if let Some(desk) = desk {
                join(ui, &api, &desk, Split::Columns, &[], 0.48);
                join(ui, &desk, &ci, Split::Rows, &[1], 0.61);
            }
            ui.pick_tab(0);
            ui.pick_pane(&api);
            meters();
        }
        "show-split" => {
            let api = terminal(ui, "api-prod-01", API);
            let api2 = terminal(ui, "api-prod-02", API.replace("api-prod-01", "api-prod-02").as_str());
            let db = terminal(ui, "db-primary", DB);
            terminal(ui, "pve-01", PVE);
            join(ui, &api, &api2, Split::Columns, &[], 0.5);
            join(ui, &api2, &db, Split::Rows, &[1], 0.55);
            ui.pick_tab(0);
            ui.pick_pane(&api);
            meters();
        }
        "show-desktop" => {
            terminal(ui, "api-prod-01", API);
            if let Some(win) = desktop(ui, host("dev-workstation-31"), (1600, 1000)) {
                let at = ui.state.borrow().tabs.iter().position(|t| t.id == win).unwrap_or(0);
                ui.pick_tab(at);
            }
        }
        "show-files" => files(ui, host("api-prod-01")),
        "show-policy" => {
            ui.open_settings("about");
            ui.api().set_policies_open(true);
        }
        "show-policy-ssh" => ui.open_settings("SSH"),
        "show-managers" => ui.open_settings("managers"),
        "show-secrets" => {
            let api = terminal(ui, "api-prod-01", API);
            terminal(ui, "pve-01", PVE);
            ui.pick_tab(0);
            ui.pick_pane(&api);
            meters();
            sign_in();
        }
        p => ui.go(p.trim_start_matches("show-")),
    }
}

/// Signing in to a host, with the logins password managers keep for it offered; never a password.
fn sign_in() {
    slint::Timer::single_shot(std::time::Duration::from_millis(600), || {
        crate::ui::with_ui(|ui| {
            let a = ui.api();
            let field = |label: &str, secret, text: &str| crate::AskField {
                label: label.into(),
                secret,
                text: text.into(),
            };
            a.set_ask_name("postgres".into());
            a.set_ask_can_save(true);
            a.set_ask_logins(crate::ui::strings(vec![
                ui.say("login-from", "1Password", "postgres · Infrastructure"),
                ui.say("login-from", "Bitwarden", "postgres · Database team"),
            ]));
            a.set_ask_can_link(true);
            a.set_ask(crate::AskData {
                kind: 2,
                title: ui.say("sign-in", "db-replica-1", "").into(),
                fields: crate::ui::model(vec![
                    field("Username", false, "postgres"),
                    field("Password", true, ""),
                ]),
                ..crate::AskData::default()
            });
            a.set_asking(true);
        });
    });
}

/// What the server the front terminal is on says of itself, along the bottom of the window.
fn meters() {
    slint::Timer::single_shot(std::time::Duration::from_millis(500), || {
        crate::ui::with_ui(|ui| {
            let row = |text: &str, value, system: &str| crate::MeterRow {
                text: text.into(),
                level: 0,
                value,
                system: system.into(),
            };
            let a = ui.api();
            a.set_meter_note("".into());
            a.set_meters_shown(true);
            a.set_meters(crate::ui::model(vec![
                row("api-prod-01", -1.0, "ubuntu"),
                row("CPU 23%", 0.23, ""),
                row("RAM 11.4 GB of 32 GB", 0.36, ""),
                row("In 4.2 MB/s, out 9.8 MB/s", -1.0, ""),
                row("Up 41 days", -1.0, ""),
                row("deploy (x2)", -1.0, ""),
                row("/ 38%", 0.38, ""),
                row("/srv 61%", 0.61, ""),
            ]));
        });
    });
}

/// An AI program asks before it changes a server.
fn ask_ai(ui: &Rc<Ui>, host: Option<&Id>) {
    use shellglow_core::access::gate::{ApprovalRequest, Approver};
    use shellglow_core::access::permissions::{Standing, Tool};
    let (Some(host), queue) = (host, ui.core.approvals.clone()) else { return };
    let command = "docker compose restart worker";
    let request = ApprovalRequest {
        id: 1,
        client: "Claude Code".into(),
        told: "Claude Code".into(),
        program: None,
        tool: Tool::RunCommand,
        host: Some(host.clone()),
        what: command.into(),
        why: "It wants to restart the worker containers after the slow query warning.".into(),
        asked_at: ui.core.now(),
        standing: Some(Standing {
            id: "1".into(),
            program: None,
            host: host.clone(),
            tool: Tool::RunCommand,
            command: command.into(),
            made_at: ui.core.now(),
        }),
        profile: None,
        place: None,
        share: None,
    };
    // Waits for an answer the picture never gives.
    ui.core.runtime.spawn(async move { queue.ask(request).await });
}

// ---- the remote desktop's picture ----

type Rgb = (u8, u8, u8);

fn put(f: &mut Frame, x: i32, y: i32, c: Rgb, alpha: f32) {
    let (w, h) = (i32::from(f.width), i32::from(f.height));
    if x < 0 || y < 0 || x >= w || y >= h {
        return;
    }
    let at = ((y * w + x) * 4) as usize;
    if let Some([r, g, b]) = f.rgba.get_mut(at..at + 3).and_then(|p| <&mut [u8; 3]>::try_from(p).ok()) {
        let mix = |old: u8, new: u8| (f32::from(old) * (1.0 - alpha) + f32::from(new) * alpha).round() as u8;
        (*r, *g, *b) = (mix(*r, c.0), mix(*g, c.1), mix(*b, c.2));
    }
}

/// A rectangle with rounded corners.
#[allow(clippy::too_many_arguments)] // A drawing call: where, how large, how round, what colour.
fn rect(f: &mut Frame, x: i32, y: i32, w: i32, h: i32, radius: i32, c: Rgb, alpha: f32) {
    for j in 0..h {
        for i in 0..w {
            let dx = if i < radius {
                radius - i
            } else if i >= w - radius {
                i - (w - radius - 1)
            } else {
                0
            };
            let dy = if j < radius {
                radius - j
            } else if j >= h - radius {
                j - (h - radius - 1)
            } else {
                0
            };
            if dx * dx + dy * dy > radius * radius {
                continue;
            }
            put(f, x + i, y + j, c, alpha);
        }
    }
}

/// Words, as the eye sees them from far away: a rounded bar.
fn words(f: &mut Frame, x: i32, y: i32, w: i32, c: Rgb) {
    rect(f, x, y, w, 8, 4, c, 0.9);
}

fn paint_desktop(f: &mut Frame) {
    let (w, h) = (i32::from(f.width), i32::from(f.height));
    // The wallpaper: deep charcoal, with a teal glow low on the right and a violet one high on the left.
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let teal = (-((fx - 0.85).powi(2) + (fy - 0.9).powi(2)) * 6.0).exp();
            let violet = (-((fx - 0.15).powi(2) + (fy - 0.1).powi(2)) * 7.0).exp();
            let base = 14.0 + 6.0 * fy;
            let r = base + 10.0 * teal + 40.0 * violet;
            let g = base + 4.0 + 70.0 * teal + 18.0 * violet;
            let b = base + 10.0 + 66.0 * teal + 70.0 * violet;
            put(f, x, y, (r as u8, g as u8, b as u8), 1.0);
        }
    }
    let panel: Rgb = (22, 27, 34);
    let card: Rgb = (28, 34, 43);
    let line: Rgb = (48, 56, 66);
    let soft: Rgb = (92, 104, 118);
    let teal: Rgb = (45, 212, 191);
    let violet: Rgb = (167, 139, 250);
    let amber: Rgb = (245, 177, 66);
    // The taskbar.
    rect(f, 0, h - 52, w, 52, 0, (17, 21, 27), 0.96);
    for (i, c) in [teal, violet, soft, amber, soft].into_iter().enumerate() {
        rect(f, w / 2 - 130 + i as i32 * 52, h - 42, 32, 32, 8, c, if i < 2 { 0.9 } else { 0.45 });
    }
    words(f, w - 110, h - 30, 70, soft);
    // A second window behind on the right: a list of files.
    let (fx, fy, fw, fh) = (w * 66 / 100, h * 46 / 100, w * 31 / 100, h * 44 / 100);
    rect(f, fx + 6, fy + 10, fw, fh, 12, (0, 0, 0), 0.35);
    rect(f, fx, fy, fw, fh, 12, panel, 1.0);
    rect(f, fx, fy + 40, fw, 1, 0, line, 1.0);
    words(f, fx + 20, fy + 16, 120, soft);
    for i in 0..((fh - 60) / 34) {
        let y = fy + 56 + i * 34;
        rect(f, fx + 20, y, 18, 14, 3, if i < 3 { amber } else { soft }, 0.8);
        words(f, fx + 50, y + 3, fw / 2 - (i * 17) % 60, soft);
    }
    // A monitoring dashboard, the window in front.
    let (x0, y0, ww, wh) = (50, 44, w * 74 / 100, h * 72 / 100);
    rect(f, x0 + 6, y0 + 10, ww, wh, 12, (0, 0, 0), 0.4);
    rect(f, x0, y0, ww, wh, 12, panel, 1.0);
    rect(f, x0, y0 + 40, ww, 1, 0, line, 1.0);
    words(f, x0 + 20, y0 + 16, 180, soft);
    for i in 0..3 {
        rect(f, x0 + ww - 30 - i * 26, y0 + 14, 12, 12, 6, line, 1.0);
    }
    // Four figures across the top.
    let tile_w = (ww - 100) / 4;
    for (i, c) in [teal, violet, teal, amber].into_iter().enumerate() {
        let tx = x0 + 20 + i as i32 * (tile_w + 20);
        rect(f, tx, y0 + 60, tile_w, 96, 10, card, 1.0);
        words(f, tx + 16, y0 + 78, tile_w / 3, soft);
        rect(f, tx + 16, y0 + 102, tile_w / 2, 22, 6, c, 0.95);
        rect(f, tx + 16, y0 + 136, tile_w - 32, 6, 3, line, 1.0);
        rect(f, tx + 16, y0 + 136, (tile_w - 32) * (40 + 13 * i as i32) / 100, 6, 3, c, 0.9);
    }
    // A line chart of requests.
    let (cx, cy, cw, ch) = (x0 + 20, y0 + 176, ww * 62 / 100, wh - 196);
    rect(f, cx, cy, cw, ch, 10, card, 1.0);
    words(f, cx + 16, cy + 16, 140, soft);
    for k in 1..5 {
        rect(f, cx + 16, cy + 40 + k * (ch - 60) / 5, cw - 32, 1, 0, line, 1.0);
    }
    let top = cy + 50;
    let span = (ch - 80) as f32;
    let curve = |t: f32, phase: f32| 0.55 + 0.2 * (t * 5.0 + phase).sin() + 0.07 * (t * 17.0 + phase).sin();
    for (c, phase, thick) in [(teal, 0.0, 3), (violet, 1.7, 2)] {
        let mut last = None;
        for i in 0..(cw - 32) {
            let t = i as f32 / (cw - 32) as f32;
            let y = top + (span * (1.0 - curve(t, phase))) as i32;
            let x = cx + 16 + i;
            if c == teal {
                for yy in y + 2..cy + ch - 12 {
                    put(f, x, yy, c, 0.12 * (1.0 - (yy - y) as f32 / (cy + ch - y) as f32));
                }
            }
            let from: i32 = last.unwrap_or(y);
            rect(f, x, from.min(y) - thick / 2, 1, (from - y).abs() + thick, 0, c, 0.95);
            last = Some(y);
        }
    }
    // Bars, and a list of services beside the chart.
    let (bx, bw) = (cx + cw + 20, ww - cw - 60);
    rect(f, bx, cy, bw, ch, 10, card, 1.0);
    words(f, bx + 16, cy + 16, 110, soft);
    for i in 0..7 {
        let y = cy + 48 + i * ((ch - 64) / 7);
        rect(f, bx + 16, y + 4, 10, 10, 5, if i == 3 { amber } else { teal }, 0.95);
        words(f, bx + 36, y + 5, bw / 3, soft);
        let bar = bw / 4;
        rect(f, bx + bw - 16 - bar, y + 2, bar, 12, 6, line, 1.0);
        rect(f, bx + bw - 16 - bar, y + 2, bar * (30 + (i * 37) % 60) / 100, 12, 6, violet, 0.85);
    }
}

// ---- files ----

/// Files and folders that are only listed: what the file page shows of a made-up place.
#[derive(Default)]
pub struct Shown {
    label: String,
    home: String,
    folders: BTreeMap<String, Vec<Entry>>,
}

fn entry(name: &str, kind: EntryKind, size: u64, modified: i64, mode: u32, owner: &str) -> Entry {
    Entry {
        name: name.into(),
        kind,
        size,
        modified: Some(modified),
        mode: Some(mode),
        owner: Some(owner.into()),
    }
}

fn refused<'a, T: Send + 'a>() -> BoxFuture<'a, shellglow_core::Result<T>> {
    Box::pin(async { Err(shellglow_core::Error::Unsupported("only a picture".into())) })
}

impl FileSystem for Shown {
    fn label(&self) -> String {
        self.label.clone()
    }
    fn home(&self) -> BoxFuture<'_, shellglow_core::Result<String>> {
        Box::pin(async { Ok(self.home.clone()) })
    }
    fn list<'a>(&'a self, path: &'a str) -> BoxFuture<'a, shellglow_core::Result<Vec<Entry>>> {
        Box::pin(async move { Ok(self.folders.get(path).cloned().unwrap_or_default()) })
    }
    fn stat<'a>(&'a self, path: &'a str) -> BoxFuture<'a, shellglow_core::Result<Entry>> {
        Box::pin(async move {
            let name = path.rsplit('/').next().unwrap_or_default();
            Ok(entry(name, EntryKind::Folder, 0, 1_797_500_000, 0o755, ""))
        })
    }
    fn read<'a>(&'a self, _: &'a str, _: u64, _: usize) -> BoxFuture<'a, shellglow_core::Result<Vec<u8>>> {
        refused()
    }
    fn write<'a>(&'a self, _: &'a str, _: u64, _: &'a [u8]) -> BoxFuture<'a, shellglow_core::Result<()>> {
        refused()
    }
    fn finish<'a>(&'a self, _: &'a str) -> BoxFuture<'a, shellglow_core::Result<()>> {
        refused()
    }
    fn mkdir<'a>(&'a self, _: &'a str) -> BoxFuture<'a, shellglow_core::Result<()>> {
        refused()
    }
    fn rename<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, shellglow_core::Result<()>> {
        refused()
    }
    fn remove<'a>(&'a self, _: &'a str, _: bool) -> BoxFuture<'a, shellglow_core::Result<()>> {
        refused()
    }
    fn chmod<'a>(&'a self, _: &'a str, _: u32) -> BoxFuture<'a, shellglow_core::Result<()>> {
        refused()
    }
    fn set_modified<'a>(&'a self, _: &'a str, _: i64) -> BoxFuture<'a, shellglow_core::Result<()>> {
        refused()
    }
}

fn files(ui: &Rc<Ui>, host: Option<&Id>) {
    use EntryKind::{File, Folder, Link};
    let (day, now) = (86_400, 1_797_586_000);
    let local = Shown {
        label: "This computer".into(),
        home: "/home/ana".into(),
        folders: [(
            "/home/ana/orbit/dist".to_string(),
            vec![
                entry("assets", Folder, 0, now - 2 * 3600, 0o755, "ana"),
                entry("migrations", Folder, 0, now - day, 0o755, "ana"),
                entry("orbit-api-2.15.0.tar.gz", File, 48_211_533, now - 1800, 0o644, "ana"),
                entry("orbit-worker-2.15.0.tar.gz", File, 31_904_118, now - 1790, 0o644, "ana"),
                entry("release-notes.md", File, 6_204, now - 1700, 0o644, "ana"),
                entry("SHA256SUMS", File, 412, now - 1690, 0o644, "ana"),
                entry("compose.prod.yml", File, 2_877, now - 3 * day, 0o644, "ana"),
            ],
        )]
        .into(),
    };
    let remote = Shown {
        label: "api-prod-01".into(),
        home: "/srv/orbit".into(),
        folders: [(
            "/srv/orbit/releases".to_string(),
            vec![
                entry("2.13.0", Folder, 0, now - 34 * day, 0o755, "deploy"),
                entry("2.14.0", Folder, 0, now - 20 * day, 0o755, "deploy"),
                entry("2.14.3", Folder, 0, now - 6 * day, 0o755, "deploy"),
                entry("current", Link, 7, now - 6 * day, 0o777, "deploy"),
                entry("orbit-api-2.14.3.tar.gz", File, 47_903_002, now - 6 * day, 0o644, "deploy"),
                entry("orbit-worker-2.14.3.tar.gz", File, 31_552_870, now - 6 * day, 0o644, "deploy"),
                entry("compose.prod.yml", File, 2_811, now - 6 * day, 0o640, "deploy"),
                entry("deploy.log", File, 182_400, now - 900, 0o640, "deploy"),
                entry(".env.production", File, 1_204, now - 40 * day, 0o600, "deploy"),
            ],
        )]
        .into(),
    };
    ui.go("files");
    let sides = [
        (0, None, Arc::new(local), "/home/ana/orbit/dist"),
        (1, host.cloned(), Arc::new(remote), "/srv/orbit/releases"),
    ];
    for (which, host, fs, path) in sides {
        ui.demo_side(which, host, fs);
        ui.file_go(which, path);
    }
}

/// A company's policy, for the picture of it: a few settings fixed. None for other pictures.
pub fn policy(page: &str) -> shellglow_policy::Policy {
    use shellglow_policy::{Layer, RawValue, Source};
    struct Company;
    impl Source for Company {
        fn read(&self, layer: Layer) -> BTreeMap<String, RawValue> {
            let s = |k: &str, v: RawValue| (k.to_string(), v);
            match layer {
                Layer::MachineManaged => [
                    s("ssh.strict_host_keys", RawValue::Str("strict".into())),
                    s("ssh.allow_legacy_algorithms", RawValue::Bool(false)),
                    s("ssh.agent_forwarding", RawValue::Bool(false)),
                    s("vault.auto_lock_minutes", RawValue::Int(15)),
                    s("vault.min_password_length", RawValue::Int(14)),
                    s("sftp.confirm_overwrite", RawValue::Bool(true)),
                ]
                .into(),
                _ => BTreeMap::new(),
            }
        }
    }
    if page.starts_with("show-policy") {
        shellglow_policy::Policy::load(&Company)
    } else {
        shellglow_policy::Policy::default()
    }
}
