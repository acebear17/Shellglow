// SPDX-License-Identifier: GPL-3.0-only
//! Drive both ends of in-memory links, including shutdown with a full input buffer.
#![allow(clippy::unwrap_used)] // Channel errors and watchdog expiry must fail this test.
use shellglow_core::{
    live::{Live, State},
    model::Protocol,
    session::{FromRemote, ToRemote, backoff, link},
    terminal::TermOptions,
};
use std::time::Duration;

#[test]
fn reconnect_delay_is_monotone_and_capped_even_for_exhausted_counters() {
    for cap in 1..=120 {
        let mut last = 0;
        for attempt in (0..100).chain([u32::MAX]) {
            let delay = backoff(attempt, cap);
            assert!((1..=cap).contains(&delay) && delay >= last);
            if attempt == 0 {
                assert_eq!(delay, 1);
            }
            last = delay;
        }
    }
}

async fn two_links() {
    let make = |id| {
        Live::new(
            id,
            "terminal",
            None,
            Protocol::Ssh,
            (40, 5),
            TermOptions::default(),
            std::sync::Arc::new(|_, _| {}),
        )
    };
    let (a, b) = (make("first"), make("second"));
    let ((first, one), (second, mut two)) = (link(), link());
    let tx = first.tx.clone();
    while tx.capacity() > 0 {
        tx.try_send(ToRemote::Data(vec![1])).unwrap();
    }
    drop(tx);
    let drive = async {
        while a.state() != State::Ready || b.state() != State::Ready {
            tokio::task::yield_now().await;
        }
        a.close();
        one.tx.closed().await;
        assert!(b.send(b"pwd".to_vec()));
        assert!(matches!(two.rx.recv().await,Some(ToRemote::Data(data)) if data==b"pwd"));
        for chunk in "東京".as_bytes().chunks(2) {
            two.tx.send(FromRemote::Data(chunk.to_vec())).await.unwrap();
        }
        two.tx.send(FromRemote::Closed { code: None, reason: "connection lost".into() }).await.unwrap();
    };
    let (closed, lost, ()) = tokio::join!(a.serve(first, &String::new), b.serve(second, &String::new), drive);
    assert_eq!(closed, (None, "closed".into()));
    assert_eq!(lost, (None, "connection lost".into()));
    assert_eq!(b.with(|t| t.row_text(0)), "東京");
    assert!(!b.send(vec![1]));
}

#[tokio::test]
async fn closing_a_backpressured_terminal_leaves_its_peer_usable() {
    tokio::time::timeout(Duration::from_secs(5), two_links()).await.unwrap();
}

#[tokio::test]
#[ignore = "soak: repeat paired terminal shutdown"]
async fn soak_terminal_lifetimes() {
    for _ in 0..1000 {
        tokio::time::timeout(Duration::from_secs(5), two_links()).await.unwrap();
    }
}
