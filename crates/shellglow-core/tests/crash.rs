// SPDX-License-Identifier: GPL-3.0-only
//! A real panic writes a local report (ADR 0004 #6). Its own process: the panic hook is global.

use shellglow_core::crash;

#[test]
fn a_forced_panic_writes_one_report_without_secrets() {
    let profile = std::env::temp_dir().join(format!("shellglow-crash-it-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&profile);
    crash::install(&profile);
    crash::note("signing in with password=hunter2");
    let went = std::panic::catch_unwind(|| {
        std::hint::black_box(None::<u8>).map_or_else(|| panic!("boom api_key=abcd1234efgh5678"), |_| ())
    });
    assert!(went.is_err());
    let reports = crash::reports(&profile);
    assert_eq!(reports.len(), 1);
    let text = std::fs::read_to_string(&reports[0]).unwrap();
    assert!(text.contains("boom"), "{text}");
    assert!(!text.contains("hunter2") && !text.contains("abcd1234efgh5678"), "{text}");
    let _ = std::fs::remove_dir_all(profile);
}
