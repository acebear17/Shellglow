// SPDX-License-Identifier: GPL-3.0-only
//! A real client talking to the real server, through memory and through the local endpoint.
#![cfg(test)]

mod end_to_end {
    use rmcp::model::{CallToolRequestParams, CallToolResult};
    use rmcp::service::{NotificationContext, RoleClient, RunningService};
    use rmcp::{ClientHandler, ServiceExt};
    use serde_json::{Value, json};
    use shellglow_core::Result;
    use shellglow_core::access::*;
    use shellglow_core::fs::BoxFuture;
    use shellglow_mcp::{BridgeError, Endpoint, EndpointError, bridge, serve, tools};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Default)]
    struct Fake {
        did: Mutex<Vec<String>>,
        hang: AtomicBool,
        /// Whose terminals were taken back.
        let_go: Mutex<Vec<String>>,
    }

    fn ready<'a, T: Send + 'a>(v: T) -> BoxFuture<'a, Result<T>> {
        Box::pin(async move { Ok(v) })
    }

    const SECRET: &str = "-----BEGIN RSA PRIVATE KEY-----\nsecretbody\n-----END RSA PRIVATE KEY-----\n\
        password=hunter2 ghp_abcdefghijklmnopqrstuvwxyz vault-value-1";

    impl Fake {
        fn note(&self, what: String) {
            self.did.lock().unwrap().push(what);
        }
        fn did(&self) -> Vec<String> {
            self.did.lock().unwrap().clone()
        }
    }

    impl Workspace for Fake {
        fn stopped(&self) {}
        fn let_go(&self, program: Option<Option<&str>>, host: Option<&str>) -> usize {
            self.let_go.lock().unwrap().push(format!("{program:?} {host:?}"));
            1
        }
        fn locked(&self) -> bool {
            false
        }
        fn asks_secret(&self, _: &str) -> bool {
            false
        }
        fn list_hosts(&self) -> BoxFuture<'_, Result<Vec<HostInfo>>> {
            let host = |id: &str| HostInfo {
                id: id.into(),
                label: format!("{id} {SECRET}"),
                os: "debian".into(),
                ..HostInfo::default()
            };
            ready(vec![host("web"), host("db")])
        }
        fn list_sessions(&self) -> BoxFuture<'_, Result<Vec<SessionInfo>>> {
            ready(vec![SessionInfo { id: "s1".into(), host: Some("web".into()), ..SessionInfo::default() }])
        }
        fn read_terminal<'a>(&'a self, _: &'a str, _: usize) -> BoxFuture<'a, Result<String>> {
            ready(SECRET.to_string())
        }
        fn run_command<'a>(
            &'a self,
            host: &'a str,
            command: &'a str,
            _: Duration,
        ) -> BoxFuture<'a, Result<CommandOutput>> {
            self.note(format!("run {host} {command}"));
            Box::pin(async move {
                if self.hang.load(Ordering::SeqCst) {
                    std::future::pending::<()>().await;
                }
                Ok(CommandOutput {
                    stdout: format!("up {SECRET}"),
                    stderr: SECRET.into(),
                    exit_code: Some(0),
                    cut: false,
                })
            })
        }
        fn send_input<'a>(&'a self, _: &'a str, text: &'a str) -> BoxFuture<'a, Result<()>> {
            self.note(format!("send {text:?}"));
            ready(())
        }
        fn resolve_path<'a>(&'a self, _: &'a str, path: &'a str) -> BoxFuture<'a, Result<String>> {
            ready(path.replacen('~', "/home/joe", 1))
        }
        fn list_files<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Vec<FileInfo>>> {
            ready(vec![FileInfo { name: SECRET.into(), ..FileInfo::default() }])
        }
        fn read_file<'a>(&'a self, _: &'a str, _: &'a str, _: usize) -> BoxFuture<'a, Result<Vec<u8>>> {
            ready(SECRET.as_bytes().to_vec())
        }
        fn write_file<'a>(&'a self, _: &'a str, path: &'a str, _: &'a [u8]) -> BoxFuture<'a, Result<()>> {
            self.note(format!("write {path}"));
            ready(())
        }
        fn list_forwards(&self) -> BoxFuture<'_, Result<Vec<ForwardInfo>>> {
            ready(vec![ForwardInfo {
                id: "f1".into(),
                host: "web".into(),
                summary: SECRET.into(),
                ..ForwardInfo::default()
            }])
        }
        fn start_forward<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<()>> {
            ready(())
        }
        fn stop_forward<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<()>> {
            ready(())
        }
        fn list_snippets(&self) -> BoxFuture<'_, Result<Vec<SnippetInfo>>> {
            ready(vec![
                SnippetInfo {
                    id: "n1".into(),
                    label: "x".into(),
                    script: "uptime".into(),
                    ..SnippetInfo::default()
                },
                SnippetInfo {
                    id: "n2".into(),
                    label: "x".into(),
                    script: SECRET.into(),
                    ..SnippetInfo::default()
                },
            ])
        }
        fn open_session<'a>(&'a self, host: &'a str) -> BoxFuture<'a, Result<String>> {
            self.note(format!("open {host}"));
            ready("s2".into())
        }
        fn close_session<'a>(&'a self, session: &'a str) -> BoxFuture<'a, Result<()>> {
            self.note(format!("close {session}"));
            ready(())
        }
        fn upload_file<'a>(
            &'a self,
            host: &'a str,
            _: &'a std::path::Path,
            remote: &'a str,
        ) -> BoxFuture<'a, Result<u64>> {
            self.note(format!("upload {host} {remote}"));
            ready(1)
        }
        fn download_file<'a>(
            &'a self,
            host: &'a str,
            remote: &'a str,
            _: &'a std::path::Path,
        ) -> BoxFuture<'a, Result<u64>> {
            self.note(format!("download {host} {remote}"));
            ready(1)
        }
        fn delete_file<'a>(&'a self, host: &'a str, path: &'a str) -> BoxFuture<'a, Result<()>> {
            self.note(format!("delete {host} {path}"));
            ready(())
        }
    }

    struct VaultValues;
    impl Scrub for VaultValues {
        fn scrub(&self, text: &str) -> String {
            text.replace("vault-value-1", "[redacted]")
        }
    }

    struct World {
        gate: Arc<Gate>,
        fake: Arc<Fake>,
        sink: Arc<MemorySink>,
        queue: Arc<ApprovalQueue>,
    }

    fn world(mode: Mode, tools: &[Tool]) -> World {
        world_with(mode, tools, GateOptions::default())
    }

    fn world_with(mode: Mode, tools: &[Tool], options: GateOptions) -> World {
        let (fake, sink, queue) =
            (Arc::new(Fake::default()), Arc::new(MemorySink::new()), Arc::new(ApprovalQueue::new()));
        let clock = Arc::new(ManualClock::new(1_800_000_000));
        let grant =
            Grant { mode, tools: tools.iter().copied().collect(), scope: Scope::All, ..Grant::default() };
        let mut permissions = PermissionSet::with_grants(vec![grant]);
        permissions.enable(1_800_000_000);
        permissions.local_folders = vec![shared()];
        let gate = Gate::new(GateParts {
            workspace: fake.clone(),
            permissions,
            audit: Audit::open(sink.clone(), clock.clone()).unwrap(),
            approver: queue.clone(),
            clock,
            scrub: Arc::new(VaultValues),
            options: GateOptions { approval_timeout: Duration::from_secs(5), ..options },
        });
        World { gate, fake, sink, queue }
    }

    #[derive(Clone, Default)]
    struct Client {
        changes: Arc<AtomicUsize>,
    }
    impl ClientHandler for Client {
        async fn on_tool_list_changed(&self, _: NotificationContext<RoleClient>) {
            self.changes.fetch_add(1, Ordering::SeqCst);
        }
    }
    type Running = RunningService<RoleClient, Client>;

    async fn connected(w: &World) -> Running {
        connected_as(w, None).await
    }

    async fn connected_as(w: &World, program: Option<Program>) -> Running {
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        tokio::spawn(serve(w.gate.clone(), program, theirs));
        Client::default().serve(ours).await.unwrap()
    }

    async fn call(c: &Running, tool: &'static str, args: Value) -> CallToolResult {
        let Value::Object(args) = args else { panic!("arguments are an object") };
        c.call_tool(CallToolRequestParams::new(tool).with_arguments(args)).await.unwrap()
    }
    fn text(r: &CallToolResult) -> String {
        r.content.iter().filter_map(|c| c.as_text()).map(|t| t.text.clone()).collect()
    }
    fn failed(r: &CallToolResult) -> bool {
        r.is_error == Some(true)
    }
    async fn names(c: &Running) -> Vec<String> {
        c.list_all_tools().await.unwrap().into_iter().map(|t| t.name.into_owned()).collect()
    }
    async fn until(test: impl Fn() -> bool) {
        for _ in 0..600 {
            if test() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("it never happened");
    }

    /// A folder of this computer shared with AI programs, holding `up.txt`.
    fn shared() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("shellglow-e2e-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("up.txt"), b"hello").unwrap();
        dir
    }

    fn every_call() -> Vec<(&'static str, Value)> {
        let up = shared().join("up.txt").to_string_lossy().into_owned();
        let down = shared().join("down.txt").to_string_lossy().into_owned();
        vec![
            ("list_hosts", json!({})),
            ("list_sessions", json!({})),
            ("read_terminal", json!({"session": "s1", "lines": 5})),
            ("run_command", json!({"host": "web", "command": "uptime", "timeout_seconds": 5})),
            ("send_input", json!({"session": "s1", "text": "uptime\n"})),
            ("list_files", json!({"host": "web", "path": "/srv"})),
            ("read_file", json!({"host": "web", "path": "~/notes", "max_bytes": 100_000})),
            ("write_file", json!({"host": "web", "path": "/srv/x", "content": "x"})),
            ("list_forwards", json!({})),
            ("start_forward", json!({"forward": "f1"})),
            ("stop_forward", json!({"forward": "f1"})),
            ("list_snippets", json!({})),
            ("run_snippet", json!({"host": "web", "snippet": "n1", "timeout_seconds": 5})),
            ("open_session", json!({"host": "web"})),
            ("close_session", json!({"session": "s1"})),
            ("upload_file", json!({"host": "web", "local": up, "remote": "/srv/up.txt"})),
            ("download_file", json!({"host": "web", "remote": "/srv/x", "local": down})),
            ("delete_file", json!({"host": "web", "path": "/srv/x"})),
        ]
    }

    #[tokio::test]
    async fn every_tool_works_as_described_and_returns_no_secret() {
        let w = world(Mode::Allow, &Tool::ALL);
        let c = connected(&w).await;
        let described = c.list_all_tools().await.unwrap();
        assert_eq!(described.len(), 18);
        let mut seen = String::new();
        for (tool, args) in every_call() {
            let t = described.iter().find(|t| t.name == tool).unwrap();
            let schema = t.schema_as_json_value();
            // The calls here use every described field, so a field the gate doesn't know would fail.
            let fields: Vec<_> = schema["properties"].as_object().unwrap().keys().cloned().collect();
            assert_eq!(fields.len(), args.as_object().unwrap().len(), "{tool}");
            assert_eq!(schema["additionalProperties"], false);
            assert!(t.description.as_ref().is_some_and(|d| d.len() > 20));
            let r = call(&c, tool, args).await;
            assert!(!failed(&r), "{tool}: {}", text(&r));
            seen += &serde_json::to_string(&r).unwrap();
        }
        // Each new tool reached the app through the gate (ADR 0021 R3).
        for d in
            ["open web", "close s1", "upload web /srv/up.txt", "download web /srv/x", "delete web /srv/x"]
        {
            assert!(w.fake.did().iter().any(|x| x == d), "{d}");
        }
        for bad in [json!({"host": "web", "command": "fail"}), json!({"host": "web", "x": SECRET})] {
            seen += &serde_json::to_string(&call(&c, "run_command", bad).await).unwrap();
        }
        let record = w.sink.lines().unwrap().join("\n");
        for secret in ["secretbody", "hunter2", "ghp_abcdef", "vault-value-1"] {
            assert!(!seen.contains(secret), "{secret} was returned");
            assert!(!record.contains(secret), "{secret} was recorded");
        }
        assert!(w.gate.audit().verify().is_ok());
    }

    #[tokio::test]
    async fn only_permitted_tools_are_offered_and_the_list_follows_the_rules() {
        let w = world(Mode::Read, &[Tool::ListHosts, Tool::ReadFile, Tool::RunCommand]);
        let c = connected(&w).await;
        assert_eq!(names(&c).await, ["list_hosts", "read_file"]);
        // Hidden tools are refused too, not just hidden.
        for (tool, args) in every_call() {
            let r = call(&c, tool, args).await;
            assert_eq!(failed(&r), !matches!(tool, "list_hosts" | "read_file"), "{tool}");
        }
        let changes = c.service().changes.clone();
        w.gate.update(|p| p.grants[0].mode = Mode::Allow);
        until(|| changes.load(Ordering::SeqCst) > 0).await;
        assert_eq!(names(&c).await, ["list_hosts", "run_command", "read_file"]);
        w.gate.kill();
        until(|| changes.load(Ordering::SeqCst) > 1).await;
        assert!(names(&c).await.is_empty());
        for (tool, args) in every_call() {
            assert!(failed(&call(&c, tool, args).await), "{tool}");
        }
    }

    #[tokio::test]
    async fn chained_commands_are_refused_end_to_end() {
        let w = world(Mode::Allow, &Tool::ALL);
        w.gate.update(|p| p.grants[0].command_allow = vec!["uptime".into()]);
        let c = connected(&w).await;
        for bad in [
            "uptime; reboot",
            "uptime && reboot",
            "uptime\nreboot",
            "uptime $(reboot)",
            "uptime `reboot`",
            "cat /etc/shadow",
        ] {
            assert!(failed(&call(&c, "run_command", json!({"host": "web", "command": bad})).await), "{bad}");
        }
        assert!(!failed(&call(&c, "run_command", json!({"host": "web", "command": "uptime"})).await));
        assert_eq!(w.fake.did(), ["run web uptime"]);
    }

    #[tokio::test]
    async fn the_person_is_asked_and_told_who_asks() {
        let w = world(Mode::Ask, &Tool::ALL);
        let c = connected(&w).await;
        let (gate, queue) = (w.gate.clone(), w.queue.clone());
        let person = tokio::spawn(async move {
            until(|| !queue.pending().is_empty()).await;
            let q = gate.pending().remove(0);
            queue.answer(q.id, true);
            q
        });
        let r = call(&c, "run_command", json!({"host": "web", "command": "uptime"})).await;
        assert!(!failed(&r));
        let q = person.await.unwrap();
        assert_eq!((q.tool, q.what.as_str()), (Tool::RunCommand, "run: uptime"));
        assert!(!q.client.is_empty() && q.client != "assistant");
    }

    #[tokio::test]
    async fn the_kill_switch_ends_a_running_call() {
        let w = world(Mode::Allow, &Tool::ALL);
        w.fake.hang.store(true, Ordering::SeqCst);
        let c = connected(&w).await;
        let (gate, fake) = (w.gate.clone(), w.fake.clone());
        tokio::spawn(async move {
            until(|| !fake.did().is_empty()).await;
            gate.kill();
        });
        let r = call(&c, "run_command", json!({"host": "web", "command": "uptime"})).await;
        assert!(failed(&r) && text(&r).contains("cancelled"));
        assert!(w.gate.active().is_empty());
    }

    #[tokio::test]
    async fn a_client_that_leaves_stops_its_calls() {
        let w = world(Mode::Allow, &Tool::ALL);
        w.fake.hang.store(true, Ordering::SeqCst);
        let c = connected(&w).await;
        let peer = c.peer().clone();
        let task = tokio::spawn(async move {
            let args = json!({"host": "web", "command": "uptime"}).as_object().cloned().unwrap();
            let _ = peer.call_tool(CallToolRequestParams::new("run_command").with_arguments(args)).await;
        });
        until(|| !w.gate.active().is_empty()).await;
        c.cancel().await.unwrap();
        let _ = task.await;
        until(|| w.gate.active().is_empty()).await;
    }

    struct Place {
        profile: PathBuf,
        address: String,
    }
    impl Place {
        fn new() -> Self {
            let id = shellglow_core::model::new_id();
            let profile = std::env::temp_dir().join(format!("shellglow-mcp-test-{id}"));
            let address = if cfg!(windows) {
                format!(r"\\.\pipe\shellglow-mcp-test-{id}")
            } else {
                profile.join("s.sock").to_string_lossy().into_owned()
            };
            Self { profile, address }
        }
        async fn start(&self, w: &World) -> std::result::Result<Endpoint, EndpointError> {
            Endpoint::start_at(w.gate.clone(), &self.profile, &self.address).await
        }
        fn token(&self) -> PathBuf {
            self.profile.join("mcp.json")
        }
    }
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.profile);
        }
    }

    fn refused(r: std::result::Result<Box<dyn bridge::Stream>, BridgeError>) -> Option<String> {
        match r {
            Err(BridgeError::Refused(why)) => Some(why),
            _ => None,
        }
    }

    #[tokio::test]
    async fn assistants_reach_the_app_through_the_local_endpoint() {
        let (w, place) = (world(Mode::Allow, &Tool::ALL), Place::new());
        assert!(matches!(bridge::connect(&place.profile, None).await, Err(BridgeError::NotRunning)));
        let endpoint = place.start(&w).await.unwrap();
        for _ in 0..2 {
            let stream = bridge::connect(&place.profile, None).await.unwrap();
            let c = Client::default().serve(stream).await.unwrap();
            let r = call(&c, "run_command", json!({"host": "web", "command": "uptime"})).await;
            assert!(!failed(&r));
            c.cancel().await.unwrap();
        }
        // Only one app at a time, and the second one doesn't disturb the first.
        assert!(matches!(place.start(&w).await, Err(EndpointError::InUse)));
        assert!(bridge::connect(&place.profile, None).await.is_ok());
        drop(endpoint);
        assert!(!place.token().exists());
        assert!(matches!(bridge::connect(&place.profile, None).await, Err(BridgeError::NotRunning)));
    }

    #[tokio::test]
    async fn a_wrong_token_and_a_closed_gate_are_turned_away() {
        let (w, place) = (world(Mode::Allow, &Tool::ALL), Place::new());
        let _endpoint = place.start(&w).await.unwrap();
        let good = std::fs::read_to_string(place.token()).unwrap();
        let mut door: Value = serde_json::from_str(&good).unwrap();
        for wrong in ["", "x", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"] {
            door["token"] = wrong.into();
            std::fs::write(place.token(), door.to_string()).unwrap();
            assert!(refused(bridge::connect(&place.profile, None).await).is_some(), "{wrong:?}");
        }
        std::fs::write(place.token(), &good).unwrap();
        assert!(bridge::connect(&place.profile, None).await.is_ok());
        w.gate.kill();
        assert!(refused(bridge::connect(&place.profile, None).await).unwrap().contains("kill switch"));
        w.gate.release();
        w.gate.update(PermissionSet::disable);
        assert!(refused(bridge::connect(&place.profile, None).await).unwrap().contains("off"));
        assert!(w.fake.did().is_empty());
    }

    #[tokio::test]
    async fn each_program_is_known_by_its_own_key() {
        let (w, place) = (world(Mode::Allow, &Tool::ALL), Place::new());
        let _endpoint = place.start(&w).await.unwrap();
        let (codex, key) = Program::connect("codex", "Codex", 0).unwrap();
        let (web, web_key) = Program::connect(programs::WEB, "Web", 0).unwrap();
        w.gate.set_programs(vec![codex, web]);
        // The rule is for Codex only.
        w.gate.update(|p| p.grants[0].programs = vec!["codex".into()]);
        let run = |key: Option<String>| {
            let profile = place.profile.clone();
            async move {
                let stream = bridge::connect(&profile, key.as_deref()).await.unwrap();
                let c = Client::default().serve(stream).await.unwrap();
                let r = call(&c, "run_command", json!({"host": "web", "command": "uptime"})).await;
                c.cancel().await.unwrap();
                failed(&r)
            }
        };
        // Set up is not yet connected: only coming in with its key counts.
        assert!(!w.gate.has_seen("codex"));
        assert!(!run(Some(key.to_string())).await, "Codex may");
        assert!(w.gate.has_seen("codex"), "it came in with its key");
        assert!(run(None).await, "a program without a key may not");
        assert!(!w.gate.has_seen(programs::WEB));
        // Set up again, with a new key: not connected until it comes in with that one.
        let (again, _) = Program::connect("codex", "Codex", 0).unwrap();
        w.gate.set_programs(vec![again]);
        assert!(!w.gate.has_seen("codex"));
        // A key Shellglow doesn't know, and the web's key on this computer's door, are turned away.
        let gone = refused(bridge::connect(&place.profile, Some("not-a-key-it-gave")).await).unwrap();
        assert!(gone.contains("isn't connected"), "{gone}");
        assert!(refused(bridge::connect(&place.profile, Some(web_key.as_str())).await).is_some());
    }

    #[tokio::test]
    async fn a_program_policy_leaves_out_is_turned_away_and_takes_no_place() {
        let (w, place) = (world(Mode::Allow, &Tool::ALL), Place::new());
        let _endpoint = place.start(&w).await.unwrap();
        let (codex, codex_key) = Program::connect("codex", "Codex", 0).unwrap();
        let (cursor, cursor_key) = Program::connect("cursor", "Cursor", 0).unwrap();
        w.gate.set_programs(vec![codex, cursor]);
        let only =
            AccessPolicy { allowed_programs: Some(["codex".into()].into()), ..AccessPolicy::default() };
        w.gate.update(|p| drop(p.tighten(&only)));
        // More often than there are places, by its key and without one: each is told why.
        for key in [Some(cursor_key.as_str()), None].into_iter().cycle().take(10) {
            let why = refused(bridge::connect(&place.profile, key).await).unwrap();
            assert!(why.contains("your organisation doesn't allow this program"), "{why}");
            assert!(!why.contains("turn it on"), "{why}");
        }
        assert!(!w.gate.has_seen("cursor"), "it never came in");
        assert!(bridge::connect(&place.profile, Some(codex_key.as_str())).await.is_ok());
    }

    /// One plain HTTP request to the web door; the status code it answers with.
    async fn ask_web(port: u16, path: &str) -> u16 {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let body = QUESTION.trim_end();
        let request = format!(
            "POST {path} HTTP/1.1\r\nHost: tunnel.example\r\nContent-Type: application/json\r\n\
             Accept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        s.write_all(request.as_bytes()).await.unwrap();
        let mut head = [0u8; 12];
        s.read_exact(&mut head).await.unwrap();
        String::from_utf8_lossy(&head[9..12]).parse().unwrap()
    }

    #[tokio::test]
    async fn the_web_door_answers_only_its_own_key() {
        let w = world(Mode::Allow, &Tool::ALL);
        let (web, key) = Program::connect(programs::WEB, "Web", 0).unwrap();
        w.gate.set_programs(vec![web]);
        let door = shellglow_mcp::WebDoor::start(w.gate.clone(), 0, key.clone()).await.unwrap();
        let port = door.port();
        assert!(door.local_address().ends_with(key.as_str()));
        assert_eq!(ask_web(port, &format!("/mcp/{}", key.as_str())).await, 200);
        for wrong in ["/mcp/", "/mcp/nope", "/", &format!("/mcp/{}x", key.as_str())] {
            assert_eq!(ask_web(port, wrong).await, 404, "{wrong}");
        }
        // Once the program is forgotten, or the kill switch is on, its address leads nowhere.
        w.gate.kill();
        assert_eq!(ask_web(port, &format!("/mcp/{}", key.as_str())).await, 404);
        w.gate.release();
        w.gate.set_programs(vec![]);
        assert_eq!(ask_web(port, &format!("/mcp/{}", key.as_str())).await, 404);
        drop(door);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err());
    }

    #[tokio::test]
    async fn the_token_file_is_private_and_new_each_time() {
        let (w, place) = (world(Mode::Allow, &Tool::ALL), Place::new());
        let endpoint = place.start(&w).await.unwrap();
        let first = std::fs::read_to_string(place.token()).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&place.token()), 0o600);
            assert_eq!(mode(std::path::Path::new(&place.address)), 0o600);
        }
        #[cfg(windows)]
        {
            let out = std::process::Command::new("icacls").arg(place.token()).output().unwrap();
            let list = String::from_utf8_lossy(&out.stdout).into_owned();
            assert_eq!(list.matches(":(").count(), 1, "{list}");
        }
        drop(endpoint);
        let mut again = place.start(&w).await;
        for _ in 0..50 {
            if again.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
            again = place.start(&w).await;
        }
        let _endpoint = again.unwrap();
        assert_ne!(first, std::fs::read_to_string(place.token()).unwrap());
    }

    const QUESTION: &str = "{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\
        \"2025-06-18\",\"capabilities\":{},\"clientInfo\":{\"name\":\"test\",\"version\":\"1\"}}}\n";

    /// Run the real program with one question on its standard input.
    async fn program(place: &Place) -> (bool, String, String) {
        use tokio::process::Command;
        let mut child = Command::new(env!("CARGO_BIN_EXE_shellglow-mcp"))
            // English, whatever the system speaks: the answers are read as text.
            .env("LC_ALL", "C")
            .arg("--profile")
            .arg(&place.profile)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        input.write_all(QUESTION.as_bytes()).await.unwrap();
        drop(input);
        let done =
            tokio::time::timeout(Duration::from_secs(20), child.wait_with_output()).await.unwrap().unwrap();
        let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
        (done.status.success(), text(done.stdout), text(done.stderr))
    }

    #[tokio::test]
    async fn the_program_explains_when_the_app_is_not_running() {
        let (ok, out, err) = program(&Place::new()).await;
        assert!(!ok);
        let answer: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(answer["id"], 7);
        assert!(answer["error"]["message"].as_str().unwrap().contains("isn't running"));
        assert!(err.contains("isn't running"));
    }

    #[tokio::test]
    async fn the_program_explains_when_access_is_off() {
        let (w, place) = (world(Mode::Allow, &Tool::ALL), Place::new());
        w.gate.update(PermissionSet::disable);
        let _endpoint = place.start(&w).await.unwrap();
        let (ok, out, err) = program(&place).await;
        assert!(!ok);
        assert!(out.contains("AI access is off") && err.contains("AI access is off"), "{out} {err}");
    }

    #[tokio::test]
    async fn the_program_carries_a_conversation() {
        let (w, place) = (world(Mode::Allow, &Tool::ALL), Place::new());
        let _endpoint = place.start(&w).await.unwrap();
        let (ok, out, err) = program(&place).await;
        assert!(ok, "{err}");
        let answer: Value = serde_json::from_str(out.lines().next().unwrap()).unwrap();
        assert_eq!(answer["id"], 7);
        assert_eq!(answer["result"]["serverInfo"]["name"], "shellglow");
        assert_eq!(answer["result"]["capabilities"]["tools"]["listChanged"], true);
        // Nothing but protocol messages may be printed, and never the token.
        let door: Value = serde_json::from_str(&std::fs::read_to_string(place.token()).unwrap()).unwrap();
        let token = door["token"].as_str().unwrap();
        assert!(!out.contains(token) && !err.contains(token));
    }

    #[tokio::test]
    async fn the_bridge_ends_when_the_app_goes_away() {
        let (w, place) = (world(Mode::Allow, &Tool::ALL), Place::new());
        let endpoint = place.start(&w).await.unwrap();
        let (mut ours, theirs) = tokio::io::duplex(1024);
        let (input, output) = tokio::io::split(theirs);
        let profile = place.profile.clone();
        let run = tokio::spawn(async move { bridge::run(&profile, None, input, output).await });
        ours.write_all(QUESTION.as_bytes()).await.unwrap();
        let mut first = [0u8; 1];
        ours.read_exact(&mut first).await.unwrap();
        drop(endpoint);
        assert!(tokio::time::timeout(Duration::from_secs(5), run).await.unwrap().unwrap().is_ok());
    }

    #[tokio::test]
    async fn a_program_forgotten_while_connected_is_a_stranger_at_once() {
        let w = world(Mode::Allow, &Tool::ALL);
        let (codex, _key) = Program::connect("codex", "Codex", 0).unwrap();
        w.gate.set_programs(vec![codex.clone()]);
        let c = connected_as(&w, Some(codex)).await;
        assert!(!names(&c).await.is_empty());
        assert!(!failed(&call(&c, "list_hosts", json!({})).await));
        // Disconnected on the AI access page: the conversation stays open, but nothing works through it.
        let changes = c.service().changes.clone();
        w.gate.set_programs(Vec::new());
        until(|| changes.load(Ordering::SeqCst) > 0).await;
        assert!(names(&c).await.is_empty());
        let r = call(&c, "list_hosts", json!({})).await;
        assert!(failed(&r) && text(&r).contains("isn't connected"), "{}", text(&r));
    }

    #[tokio::test]
    async fn one_endless_line_ends_the_conversation() {
        let w = world(Mode::Allow, &Tool::ALL);
        let (mut ours, theirs) = tokio::io::duplex(64 * 1024);
        let served = tokio::spawn(serve(w.gate.clone(), None, theirs));
        let chunk = vec![b'a'; 64 * 1024];
        let flood = async {
            for _ in 0..(4 << 4) {
                ours.write_all(&chunk).await?;
            }
            Ok::<_, std::io::Error>(())
        };
        // 4 MiB without an end of line: the server stops reading long before.
        let sent = tokio::time::timeout(Duration::from_secs(20), flood).await.unwrap();
        assert!(sent.is_err());
        tokio::time::timeout(Duration::from_secs(5), served).await.unwrap().unwrap();
        assert!(w.sink.lines().unwrap().is_empty());
    }

    #[tokio::test]
    async fn strangers_cannot_take_the_places_of_assistants() {
        let (w, place) = (world(Mode::Allow, &Tool::ALL), Place::new());
        let _endpoint = place.start(&w).await.unwrap();
        let mut strangers = Vec::new();
        for _ in 0..10 {
            #[cfg(windows)]
            let mut s = {
                let mut tries = 0;
                loop {
                    match tokio::net::windows::named_pipe::ClientOptions::new().open(&place.address) {
                        Ok(s) => break s,
                        Err(_) if tries < 40 => tries += 1,
                        Err(e) => panic!("{e}"),
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
            };
            #[cfg(not(windows))]
            let mut s = tokio::net::UnixStream::connect(&place.address).await.unwrap();
            s.write_all(b"shellglow-mcp 1 abc\n").await.unwrap();
            let mut said = Vec::new();
            while !said.ends_with(b"\n") {
                said.push(s.read_u8().await.unwrap());
            }
            s.write_all(b"a-proof-it-made-up\n").await.unwrap();
            said.clear();
            while !said.ends_with(b"\n") {
                said.push(s.read_u8().await.unwrap());
            }
            assert!(said.starts_with(b"no "));
            // It stays, as long as it is let.
            strangers.push(s);
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        assert!(bridge::connect(&place.profile, None).await.is_ok());
    }

    #[tokio::test]
    async fn the_web_door_follows_policy_and_has_room_for_so_many() {
        let w = world(Mode::Allow, &Tool::ALL);
        let (web, key) = Program::connect(programs::WEB, "Web", 0).unwrap();
        w.gate.set_programs(vec![web]);
        let door = shellglow_mcp::WebDoor::start(w.gate.clone(), 0, key.clone()).await.unwrap();
        let (port, path) = (door.port(), format!("/mcp/{}", key.as_str()));
        // Every conversation holds a place until it ends.
        for _ in 0..16 {
            assert_eq!(ask_web(port, &path).await, 200);
        }
        assert_eq!(ask_web(port, &path).await, 404);
        // Policy can shut assistants on the web out, whatever the person allowed.
        let w = world(Mode::Allow, &Tool::ALL);
        let (web, key) = Program::connect(programs::WEB, "Web", 0).unwrap();
        w.gate.set_programs(vec![web]);
        let door = shellglow_mcp::WebDoor::start(w.gate.clone(), 0, key.clone()).await.unwrap();
        let (port, path) = (door.port(), format!("/mcp/{}", key.as_str()));
        assert_eq!(ask_web(port, &path).await, 200);
        w.gate.update(|p| {
            drop(p.tighten(&AccessPolicy { web_allowed: Some(false), ..AccessPolicy::default() }))
        });
        assert_eq!(ask_web(port, &path).await, 404);
        assert!(w.gate.tools_for(w.gate.program(programs::WEB).as_ref()).is_empty());
    }

    #[tokio::test]
    async fn a_web_caller_that_never_sends_its_body_is_turned_away() {
        let w = world(Mode::Allow, &Tool::ALL);
        let (web, key) = Program::connect(programs::WEB, "Web", 0).unwrap();
        w.gate.set_programs(vec![web]);
        let door = shellglow_mcp::WebDoor::start(w.gate.clone(), 0, key.clone()).await.unwrap();
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", door.port())).await.unwrap();
        let request = format!(
            "POST /mcp/{} HTTP/1.1\r\nHost: tunnel.example\r\nContent-Type: application/json\r\n\
             Accept: application/json, text/event-stream\r\nContent-Length: 100\r\n\r\n{{",
            key.as_str()
        );
        s.write_all(request.as_bytes()).await.unwrap();
        let mut head = [0u8; 12];
        tokio::time::timeout(Duration::from_secs(30), s.read_exact(&mut head)).await.unwrap().unwrap();
        assert_eq!(&head[9..12], b"404");
    }

    /// How much a program does on its own changes what its calls come to, never which tools there are or what
    /// they take (ADR 0021 R12, R13): an assistant needs nothing new to work with it.
    #[tokio::test]
    async fn profiles_pauses_and_limits_reach_an_assistant_as_plain_answers_to_the_same_tools() {
        let w = world(Mode::Allow, &Tool::ALL);
        let c = connected(&w).await;
        let tools = names(&c).await;
        assert_eq!(tools.len(), 18);
        let uptime = || json!({"host": "web", "command": "uptime"});
        // Assisted: a rule that allows is still asked about, and the answer comes once the person said yes.
        w.gate.update(|p| p.autonomy = Some(Autonomy::Assisted));
        let asked = {
            let c = c.peer().clone();
            tokio::spawn(async move {
                let Value::Object(args) = json!({"host": "web", "command": "uptime"}) else { unreachable!() };
                c.call_tool(CallToolRequestParams::new("run_command").with_arguments(args)).await.unwrap()
            })
        };
        until(|| !w.queue.pending().is_empty()).await;
        let q = w.queue.pending().remove(0);
        assert_eq!(q.profile, Some(Autonomy::Assisted));
        assert!(w.queue.answer(q.id, true));
        assert!(!failed(&asked.await.unwrap()));
        // Full, with a limit: it goes on alone as far as the limit, then is told it is paused.
        w.gate.update(|p| {
            p.autonomy = Some(Autonomy::Full);
            p.limits = Limits { per_window: Some(2), ..Limits::NONE };
        });
        for _ in 0..2 {
            assert!(!failed(&call(&c, "run_command", uptime()).await));
        }
        let over = call(&c, "run_command", uptime()).await;
        assert!(failed(&over) && text(&over).contains("as many changes as it may"), "{}", text(&over));
        assert!(w.queue.pending().is_empty());
        // Paused, it still reads what it may read, and only a person lets it go on.
        assert!(!failed(&call(&c, "list_hosts", json!({})).await));
        assert!(failed(
            &call(&c, "write_file", json!({"host": "web", "path": "/srv/x", "content": "x"})).await
        ));
        assert!(w.gate.resume(None).unwrap());
        assert!(!failed(&call(&c, "run_command", uptime()).await));
        // The same tools all along, taking the same things.
        assert_eq!(names(&c).await, tools);
        let runs = w.fake.did().iter().filter(|d| d.starts_with("run web uptime")).count();
        assert_eq!(runs, 4, "each one that was let through ran once");
    }

    #[tokio::test]
    async fn an_assistant_that_went_away_keeps_no_terminal() {
        // Long enough that coming back in time doesn't depend on how busy the machine is.
        let away = Duration::from_millis(1500);
        let options = GateOptions { handback_after: away, ..GateOptions::default() };
        let w = world_with(Mode::Allow, &Tool::ALL, options);
        let (codex, _key) = Program::connect("codex", "Codex", 0).unwrap();
        w.gate.set_programs(vec![codex.clone()]);
        let let_go = |w: &World| w.fake.let_go.lock().unwrap().len();
        // Two conversations of the same program: it is here while one of them lasts.
        let first = connected_as(&w, Some(codex.clone())).await;
        let second = connected_as(&w, Some(codex.clone())).await;
        assert!(w.gate.is_here(Some("codex")) && !w.gate.is_here(None));
        first.cancel().await.unwrap();
        tokio::time::sleep(away + Duration::from_millis(300)).await;
        assert!(w.gate.is_here(Some("codex")));
        assert_eq!(let_go(&w), 0);
        // The last one ends, and it comes back in time: nothing is taken from it.
        second.cancel().await.unwrap();
        until(|| !w.gate.is_here(Some("codex"))).await;
        let back = connected_as(&w, Some(codex.clone())).await;
        tokio::time::sleep(away + Duration::from_millis(300)).await;
        assert_eq!(let_go(&w), 0);
        // Gone for good: what it held goes back to the person, and that is on record.
        back.cancel().await.unwrap();
        until(|| let_go(&w) == 1).await;
        assert_eq!(*w.fake.let_go.lock().unwrap(), ["Some(Some(\"codex\")) None"]);
        until(|| w.sink.lines().unwrap().join("\n").contains("the program is not connected any more")).await;
        assert!(w.gate.audit().verify().is_ok());
    }

    #[test]
    fn every_tool_has_a_valid_description() {
        for t in Tool::ALL {
            let d = tools::describe(t);
            assert_eq!(d.name, t.id());
            let hints = d.annotations.clone().unwrap();
            assert_eq!(hints.read_only_hint, Some(t.only_reads()));
            let schema = d.schema_as_json_value();
            for needed in schema["required"].as_array().unwrap() {
                assert!(schema["properties"].get(needed.as_str().unwrap()).is_some());
            }
        }
    }
}
