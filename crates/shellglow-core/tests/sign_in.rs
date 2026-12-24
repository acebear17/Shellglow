// SPDX-License-Identifier: GPL-3.0-only
//! What a person is told when an SSH server refuses them, against a server made here.
// A failure here is a failed test.
#![allow(clippy::unwrap_used, clippy::panic)]

use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::server::Auth;
use russh::{MethodKind, MethodSet};
use shellglow_core::fs::BoxFuture;
use shellglow_core::secret::Secret;
use shellglow_core::session::net::Tcp;
use shellglow_core::session::ssh::{self, Env, HostKeyPolicy, KeyMaterial, Target};
use shellglow_core::session::{Answer, MemoryKnownHosts, Prompter, Question};
use shellglow_core::tools::keygen::{self, KeyKind};
use std::sync::Arc;
use std::time::Duration;

/// Refuses every password; takes a key only as the first of two steps, when told to.
struct Refuses {
    key_is_half: bool,
}

impl russh::server::Handler for Refuses {
    type Error = russh::Error;
    async fn auth_publickey(
        &mut self,
        _: &str,
        _: russh::server::VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        Ok(match self.key_is_half {
            true => Auth::Reject {
                proceed_with_methods: Some(MethodSet::from([MethodKind::HostBased].as_slice())),
                partial_success: true,
            },
            false => Auth::reject(),
        })
    }
}

/// Dismisses every question.
struct Nobody;
impl Prompter for Nobody {
    fn ask(&self, _: Question) -> BoxFuture<'_, Answer> {
        Box::pin(async { Answer::Cancel })
    }
    fn log(&self, _: String) {}
}

async fn refused(methods: &[MethodKind], key_is_half: bool, keys: Vec<KeyMaterial>) -> String {
    let mut config = russh::server::Config::default();
    config.methods = MethodSet::from(methods);
    config.keys = vec![russh::keys::PrivateKey::from(Ed25519Keypair::from_seed(&[7; 32]))];
    config.auth_rejection_time = Duration::from_millis(1);
    let config = Arc::new(config);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        if let Ok(s) = russh::server::run_stream(config, stream, Refuses { key_is_half }).await {
            let _ = s.await;
        }
    });
    let target = Target {
        host: "127.0.0.1".into(),
        port,
        user: "ana".into(),
        keys,
        host_keys: HostKeyPolicy::AcceptNew,
        ..Target::default()
    };
    let env = Env {
        dialer: Arc::new(Tcp::default()),
        known: Arc::new(MemoryKnownHosts::default()),
        prompter: Arc::new(Nobody),
        x11: Arc::new(shellglow_core::session::x11::ThisComputer),
    };
    match ssh::connect(&target, &env).await {
        Err(e) => e.to_string(),
        Ok(_) => panic!("it was let in"),
    }
}

async fn key(passphrase: Option<&str>) -> KeyMaterial {
    let made = keygen::generate(KeyKind::Ed25519, String::new(), passphrase.map(Secret::new)).await.unwrap();
    KeyMaterial { label: "mine".into(), private: made.private, passphrase: None, certificate: None }
}

const ONLY_KEYS: &[MethodKind] = &[MethodKind::PublicKey];

#[tokio::test]
async fn a_refused_key_says_so_and_that_passwords_are_not_allowed() {
    assert_eq!(
        refused(ONLY_KEYS, false, vec![key(None).await]).await,
        "sign-in failed: 127.0.0.1 didn't accept the sign-in for ana. Your SSH key didn't work, and the server doesn't allow passwords. Check the username, or add your key to the server."
    );
}

#[tokio::test]
async fn a_key_that_stayed_locked_is_not_said_to_have_been_tried() {
    assert_eq!(
        refused(ONLY_KEYS, false, vec![key(Some("open")).await]).await,
        "sign-in failed: 127.0.0.1 didn't accept the sign-in for ana. Your SSH key wasn't unlocked, so it wasn't tried. The server doesn't allow passwords. Connect again and enter its passphrase."
    );
}

#[tokio::test]
async fn without_a_key_the_person_is_told_to_choose_one() {
    assert_eq!(
        refused(ONLY_KEYS, false, Vec::new()).await,
        "sign-in failed: 127.0.0.1 didn't accept the sign-in for ana. There was no SSH key to try, and the server doesn't allow passwords. Choose a key for this host."
    );
}

#[tokio::test]
async fn a_key_that_was_only_half_of_it_is_not_said_to_have_failed() {
    assert_eq!(
        refused(ONLY_KEYS, true, vec![key(None).await]).await,
        "sign-in failed: 127.0.0.1 didn't accept the sign-in for ana. The server accepted part of the sign-in, but asks for more."
    );
}
