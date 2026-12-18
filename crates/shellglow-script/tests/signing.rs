// SPDX-License-Identifier: GPL-3.0-only
//! Signed scripts.
// A failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;
use common::*;
use shellglow_script::execution::*;
use shellglow_script::policy::ScriptPolicy;
use shellglow_script::registry::OnConflict;
use shellglow_script::signing::{Signature, sign, verify};

/// A key made for this run, and its public half as policy lists it.
fn key() -> (Vec<u8>, String) {
    let k = ring::signature::Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
    let s: Signature = serde_json::from_str(&sign(b"", k.as_ref()).unwrap()).unwrap();
    (k.as_ref().to_vec(), s.key)
}

#[test]
fn only_the_exact_text_signed_by_a_trusted_key_counts() {
    let ((ours, trusted), (theirs, _)) = (key(), key());
    let trusted = vec!["not base64!".to_string(), trusted];
    let good = sign(b"return 1", &ours).unwrap();
    assert_eq!(verify(b"return 1", &good, &trusted).unwrap(), trusted[1]);
    assert!(verify(b"return 2", &good, &trusted).unwrap_err().contains("changed"));
    assert!(verify(b"return 1", &good, &[]).unwrap_err().contains("trust"));
    assert!(
        verify(b"return 1", &sign(b"return 1", &theirs).unwrap(), &trusted).unwrap_err().contains("trust")
    );
    // Someone else's signature under our key's name.
    let mut forged: Signature = serde_json::from_str(&sign(b"return 1", &theirs).unwrap()).unwrap();
    forged.key = trusted[1].clone();
    assert!(verify(b"return 1", &serde_json::to_string(&forged).unwrap(), &trusted).is_err());
    let mut other: Signature = serde_json::from_str(&good).unwrap();
    other.algorithm = "none".into();
    assert!(verify(b"return 1", &serde_json::to_string(&other).unwrap(), &trusted).is_err());
    for broken in ["", "{}", "null", "{\"algorithm\":\"ed25519\",\"key\":\"\",\"signature\":\"\"}"] {
        assert!(verify(b"return 1", broken, &trusted).is_err(), "{broken}");
    }
    assert!(sign(b"x", b"no key").is_err());
}

#[test]
fn the_signature_is_plain_rfc_8032() {
    // RFC 8032, 7.1, test 1: the empty message.
    let hex = |h: &str| {
        (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect::<Vec<u8>>()
    };
    let b64 = |b: &[u8]| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b);
    let public = b64(&hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"));
    let signature = b64(&hex(
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
    ));
    let file =
        serde_json::json!({ "algorithm": "ed25519", "key": public, "signature": signature }).to_string();
    assert!(verify(b"", &file, &[public]).is_ok());
}

#[tokio::test(flavor = "multi_thread")]
#[cfg_attr(not(any(windows, target_os = "linux")), ignore = "no contained worker on this system")]
async fn with_signing_required_nothing_else_runs() {
    let (ours, trusted) = key();
    let policy =
        ScriptPolicy { require_signed: true, trusted_signers: vec![trusted], ..ScriptPolicy::default() };
    let bed = with(Options { policy, worker: Some(worker()), ..Options::default() });
    let lib = bed.engine.library();
    let source = "-- @name s\n-- @api 1\nreturn require('tools')";
    let run = |id: &str| bed.run(ExecutionRequest::new(ScriptSource::Library(id.into())));

    lib.save_module("tools", "return 42", None).unwrap();
    let s = lib
        .import("s.lua", "", source, Some(&sign(source.as_bytes(), &ours).unwrap()), &OnConflict::Stop)
        .unwrap();
    let r = run(&s.id).await;
    assert_eq!(
        (code(&r), r.error.as_ref().unwrap().message.contains("module 'tools'")),
        ("policy.denied", true)
    );

    lib.save_module("tools", "return 42", Some(&sign(b"return 42", &ours).unwrap())).unwrap();
    let r = run(&s.id).await;
    assert_eq!((r.status, r.result), (Status::Completed, Some(serde_json::json!(42))));

    // Text from an editor is unsigned, and so is a script once edited.
    assert_eq!(code(&bed.lua("return 1").await), "policy.denied");
    let edited = lib.save(&s.id, "return 1", &s.content_hash).unwrap();
    assert_eq!(code(&run(&edited.id).await), "policy.denied");
    // Changed on disk, with its signature left as it was.
    let t = lib
        .import("t.lua", "", source, Some(&sign(source.as_bytes(), &ours).unwrap()), &OnConflict::Stop)
        .unwrap();
    std::fs::write(lib.root().join("library/t.lua"), "return 'changed'").unwrap();
    assert_eq!(code(&run(&t.id).await), "policy.denied");
    // Those that come with the app are part of its own signed program.
    let r =
        bed.run(on(ExecutionRequest::new(ScriptSource::Library("builtin:uptime".into())), &["web01"])).await;
    assert_eq!(r.status, Status::Completed, "{:?}", r.error);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signature_grants_nothing() {
    let (ours, trusted) = key();
    let policy =
        ScriptPolicy { require_signed: true, trusted_signers: vec![trusted], ..ScriptPolicy::default() };
    let bed = with(Options { policy, worker: Some(worker()), ..Options::default() });
    let source = "-- @name s\n-- @api 1\n-- @permission sessions.connect\nreturn 1";
    let sig = sign(source.as_bytes(), &ours).unwrap();
    let s = bed.engine.library().import("s.lua", "", source, Some(&sig), &OnConflict::Stop).unwrap();
    let (_, v) =
        bed.engine.launch(on(ExecutionRequest::new(ScriptSource::Library(s.id)), &["web01"])).unwrap();
    assert_eq!(v.status, Status::AwaitingPermission, "verified, it still asks");
    assert!(v.request.is_some());
    bed.engine.cancel_all();
}
