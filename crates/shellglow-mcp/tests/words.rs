// SPDX-License-Identifier: GPL-3.0-only
//! What the bridge tells a person is in their language; the protocol around it is not translated. The language
//! is one for the whole process, so this runs in a process of its own.
// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use shellglow_core::words;
use shellglow_mcp::{BridgeError, bridge};

#[tokio::test]
async fn the_bridge_s_answer_is_in_the_person_s_language() {
    let english = BridgeError::NotRunning.to_string();
    words::use_language("de");
    let nowhere = std::env::temp_dir().join(format!("shellglow-words-{}", std::process::id()));
    let asked = br#"{"jsonrpc":"2.0","id":7,"method":"initialize"}
"#;
    let mut out = Vec::new();
    let ended = bridge::run(&nowhere, None, &asked[..], &mut out).await;
    assert!(matches!(ended, Err(BridgeError::NotRunning)));
    let answer: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(answer["jsonrpc"], "2.0");
    assert_eq!(answer["error"]["code"], -32000);
    let said = answer["error"]["message"].as_str().unwrap();
    assert_ne!(said, english);
    assert!(said.contains("Shellglow"), "{said}");
    let refused = bridge::connect(&nowhere, Some("not a key")).await.err().unwrap().to_string();
    assert!(!refused.contains("said no") && !refused.contains("isn't valid"), "{refused}");
}
