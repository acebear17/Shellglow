// SPDX-License-Identifier: GPL-3.0-only
//! Sessions against a server in this process: IronRDP's own accepting side over real TCP and TLS, with a
//! picture sent the way a server sends one. Nothing here stands in for the protocol: the bytes are RDP.

use super::*;
use crate::desktop::keys::Stroke;
use crate::transfer::testing::{test_certificate, test_tls_acceptor};
use ironrdp_acceptor::{Acceptor, BeginResult};
use ironrdp_pdu::Action;
use ironrdp_pdu::bitmap::{BitmapData, BitmapUpdateData, Compression};
use ironrdp_pdu::fast_path::{EncryptionFlags, FastPathHeader, FastPathUpdatePdu, Fragmentation, UpdateCode};
use ironrdp_pdu::geometry::InclusiveRectangle;
use ironrdp_pdu::input::fast_path::{FastPathInput, FastPathInputEvent};
use ironrdp_pdu::nego::SecurityProtocol;
use ironrdp_pdu::rdp::capability_sets::{self as caps, CapabilitySet};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};

pub(crate) const NAME: &str = "ada";
pub(crate) const PASSWORD: &str = "the right one";
const SIZE: DesktopSize = DesktopSize { width: 64, height: 48 };

/// What the server does once a session is running.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Then {
    /// Paints a red square and listens.
    Stay,
    /// Paints, then goes away without a word.
    Vanish,
}

/// What the server saw of the client.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Seen {
    /// The session began.
    Running,
    Text(u16),
    Mouse(u16, u16),
    /// The connection is gone.
    Gone,
}

fn capabilities() -> Vec<CapabilitySet> {
    vec![
        CapabilitySet::General(caps::General {
            extra_flags: caps::GeneralExtraFlags::FASTPATH_OUTPUT_SUPPORTED,
            ..Default::default()
        }),
        CapabilitySet::Bitmap(caps::Bitmap {
            pref_bits_per_pix: 32,
            desktop_width: SIZE.width,
            desktop_height: SIZE.height,
            desktop_resize_flag: true,
            drawing_flags: caps::BitmapDrawingFlags::empty(),
        }),
        CapabilitySet::Order(caps::Order::new(
            caps::OrderFlags::empty(),
            caps::OrderSupportExFlags::empty(),
            2048,
            224,
        )),
        CapabilitySet::Pointer(caps::Pointer { color_pointer_cache_size: 32, pointer_cache_size: 32 }),
        CapabilitySet::Input(caps::Input {
            input_flags: caps::InputFlags::SCANCODES
                | caps::InputFlags::MOUSEX
                | caps::InputFlags::FASTPATH_INPUT
                | caps::InputFlags::UNICODE
                | caps::InputFlags::FASTPATH_INPUT_2,
            keyboard_layout: 0,
            keyboard_type: None,
            keyboard_subtype: 0,
            keyboard_function_key: 12,
            keyboard_ime_filename: String::new(),
        }),
        CapabilitySet::VirtualChannel(caps::VirtualChannel {
            flags: caps::VirtualChannelFlags::NO_COMPRESSION,
            chunk_size: None,
        }),
        CapabilitySet::MultiFragmentUpdate(caps::MultifragmentUpdate { max_request_size: 16_777_215 }),
    ]
}

/// A square of one colour at (8, 4), 16 pixels wide and 8 high, as an uncompressed 16-bit picture.
fn square(rgb565: u16) -> Vec<u8> {
    let pixels: Vec<u8> = std::iter::repeat_n(rgb565.to_le_bytes(), 16 * 8).flatten().collect();
    let update = BitmapUpdateData {
        rectangles: vec![BitmapData {
            rectangle: InclusiveRectangle { left: 8, top: 4, right: 23, bottom: 11 },
            width: 16,
            height: 8,
            bits_per_pixel: 16,
            compression_flags: Compression::empty(),
            compressed_data_header: None,
            bitmap_data: &pixels,
        }],
    };
    let data = ironrdp_core::encode_vec(&update).unwrap();
    let update = FastPathUpdatePdu {
        fragmentation: Fragmentation::Single,
        update_code: UpdateCode::Bitmap,
        compression_flags: None,
        compression_type: None,
        data: &data,
    };
    let mut out =
        ironrdp_core::encode_vec(&FastPathHeader::new(EncryptionFlags::empty(), ironrdp_core::size(&update)))
            .unwrap();
    out.extend(ironrdp_core::encode_vec(&update).unwrap());
    out
}

async fn serve(stream: TcpStream, nla: bool, then: Then, seen: mpsc::UnboundedSender<Seen>) {
    let security =
        if nla { SecurityProtocol::HYBRID | SecurityProtocol::HYBRID_EX } else { SecurityProtocol::SSL };
    let creds = ironrdp_pdu::rdp::client_info::Credentials {
        username: NAME.into(),
        password: PASSWORD.into(),
        domain: None,
    };
    let mut acceptor = Acceptor::new(security, SIZE, capabilities(), Some(creds));
    let Ok(BeginResult::ShouldUpgrade(stream)) =
        ironrdp_acceptor::accept_begin(TokioFramed::new(stream), &mut acceptor).await
    else {
        let _ = seen.send(Seen::Gone);
        return;
    };
    let Ok(stream) = test_tls_acceptor().accept(stream).await else {
        let _ = seen.send(Seen::Gone);
        return;
    };
    let mut framed = TokioFramed::new(stream);
    acceptor.mark_security_upgrade_as_done();
    let key = public_key(&test_certificate()).unwrap();
    let signed_in =
        ironrdp_acceptor::accept_credssp(&mut framed, &mut acceptor, "localhost".into(), key, None, None)
            .await;
    if signed_in.is_err() {
        let _ = seen.send(Seen::Gone);
        return;
    }
    let Ok((mut framed, _result)) = ironrdp_acceptor::accept_finalize(framed, &mut acceptor).await else {
        let _ = seen.send(Seen::Gone);
        return;
    };
    let _ = seen.send(Seen::Running);
    // Pure red, in the five-six-five bits a 16-bit picture has.
    let (stream, _) = framed.get_inner_mut();
    stream.write_all(&square(0xF800)).await.unwrap();
    stream.flush().await.unwrap();
    if then == Then::Vanish {
        return;
    }
    while let Ok((action, bytes)) = framed.read_pdu().await {
        if action != Action::FastPath {
            continue;
        }
        let Ok(input) = ironrdp_core::decode::<FastPathInput>(&bytes) else { continue };
        for event in input.0 {
            let _ = match event {
                FastPathInputEvent::UnicodeKeyboardEvent(flags, unit) if flags.is_empty() => {
                    seen.send(Seen::Text(unit))
                }
                FastPathInputEvent::MouseEvent(m) => seen.send(Seen::Mouse(m.x_position, m.y_position)),
                _ => Ok(()),
            };
        }
    }
    let _ = seen.send(Seen::Gone);
}

/// A server on this computer; what it sees comes back on the channel. IronRDP's accepting side can't move
/// between threads while it signs someone in, so the server has a thread of its own.
pub(crate) async fn server(nla: bool, then: Then) -> (u16, mpsc::UnboundedReceiver<Seen>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let (seen, saw) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let local = tokio::task::LocalSet::new();
        local.block_on(&runtime, async move {
            let listener = TcpListener::from_std(listener).unwrap();
            // Over when the test is: nobody listens for what the server saw.
            while !seen.is_closed() {
                tokio::select! {
                    Ok((stream, _)) = listener.accept() => {
                        tokio::task::spawn_local(serve(stream, nla, then, seen.clone()));
                    }
                    () = seen.closed() => {}
                }
            }
        });
    });
    (port, saw)
}

/// Says yes or no to a certificate, and remembers being asked.
struct Says {
    yes: bool,
    asked: Mutex<Vec<Shown>>,
}

impl Says {
    fn new(yes: bool) -> Self {
        Self { yes, asked: Mutex::default() }
    }
    fn asked(&self) -> Vec<Shown> {
        self.asked.lock().unwrap().clone()
    }
}

impl Judge for Says {
    fn certificate<'a>(&'a self, shown: &'a Shown) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.asked.lock().unwrap().push(shown.clone());
            if self.yes { Ok(()) } else { Err(Error::HostKey("refused".into())) }
        })
    }
}

fn options(port: u16, password: &str) -> RdpOptions {
    let mut o = RdpOptions::new("localhost", NAME, Secret::new(password.to_string()));
    o.port = port;
    o.width = SIZE.width;
    o.height = SIZE.height;
    o.timeout = Duration::from_secs(10);
    o
}

async fn reach(port: u16) -> BoxStream {
    Box::new(TcpStream::connect(("127.0.0.1", port)).await.unwrap())
}

async fn next(events: &mut mpsc::Receiver<RemoteEvent>) -> RemoteEvent {
    tokio::time::timeout(Duration::from_secs(10), events.recv())
        .await
        .expect("an event in time")
        .expect("an event")
}

async fn saw(seen: &mut mpsc::UnboundedReceiver<Seen>) -> Seen {
    tokio::time::timeout(Duration::from_secs(10), seen.recv())
        .await
        .expect("the server in time")
        .expect("the server")
}

/// The fingerprint a person would compare: SHA-256 of the certificate.
pub(crate) fn fingerprint() -> String {
    hex(&Sha256::digest(test_certificate()))
}

#[tokio::test(flavor = "multi_thread")]
async fn signs_in_with_nla_after_the_certificate_was_accepted() {
    let (port, mut seen) = server(true, Then::Stay).await;
    let judge = Says::new(true);
    let (remote, mut events) = connect(reach(port).await, options(port, PASSWORD), &judge).await.unwrap();

    // The self-signed certificate was shown once, and what is reported is what was accepted.
    let asked = judge.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].host, "localhost");
    assert_eq!(asked[0].port, port);
    assert_eq!(asked[0].fingerprint, fingerprint());
    let security = remote.security();
    assert_eq!(security.kind, Kind::Rdp);
    assert_eq!(security.exposure, Exposure::Encrypted);
    assert_eq!(security.nla, Some(true));
    assert_eq!(security.fingerprint, Some(fingerprint()));
    assert!(security.pinned);
    assert!(security.protection.starts_with("TLS"), "{}", security.protection);
    assert_eq!(saw(&mut seen).await, Seen::Running);
    remote.close();
    while next(&mut events).await != RemoteEvent::Closed(None) {}
}

#[tokio::test(flavor = "multi_thread")]
async fn draws_what_the_server_paints_and_passes_input_on() {
    let (port, mut seen) = server(true, Then::Stay).await;
    let screen = Arc::new(Screen::new(SIZE.width, SIZE.height, 1 << 20).unwrap());
    let mut o = options(port, PASSWORD);
    o.screen = Some(screen.clone());
    let (remote, mut events) = connect(reach(port).await, o, &Says::new(true)).await.unwrap();
    assert_eq!(saw(&mut seen).await, Seen::Running);

    assert_eq!(next(&mut events).await, RemoteEvent::Changed);
    {
        let frame = screen.lock();
        assert_eq!((frame.width, frame.height), (SIZE.width, SIZE.height));
        let at = |x: usize, y: usize| {
            let i = (y * usize::from(frame.width) + x) * 4;
            [frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2], frame.rgba[i + 3]]
        };
        // Inside the square: red, and opaque. Around it: still black.
        for (x, y) in [(8, 4), (23, 11), (15, 7)] {
            let [r, g, b, a] = at(x, y);
            assert!(r > 240 && g == 0 && b == 0 && a == 255, "({x}, {y}) is {:?}", at(x, y));
        }
        for (x, y) in [(7, 4), (24, 11), (8, 3), (8, 12)] {
            assert_eq!(at(x, y), [0, 0, 0, 255], "({x}, {y})");
        }
    }
    let changes = screen.take();
    assert!(changes.resized || !changes.damage.is_empty());

    remote.send(Input::Strokes(vec![Stroke::Text('é')])).unwrap();
    remote.send(Input::Pointer { x: 30, y: 20, buttons: 0 }).unwrap();
    assert_eq!(saw(&mut seen).await, Seen::Text(u16::from(b'\xe9')));
    assert_eq!(saw(&mut seen).await, Seen::Mouse(30, 20));

    remote.close();
    while next(&mut events).await != RemoteEvent::Closed(None) {}
    assert_eq!(saw(&mut seen).await, Seen::Gone);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_password_is_a_sign_in_failure() {
    let (port, _seen) = server(true, Then::Stay).await;
    let Err(e) = connect(reach(port).await, options(port, "not it"), &Says::new(true)).await else {
        panic!("a wrong password was let in")
    };
    assert!(matches!(e, Error::Auth(_)), "{e:?}");
    // What is said doesn't repeat the password.
    assert!(!e.to_string().contains("not it"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_certificate_ends_it_before_the_sign_in() {
    let (port, mut seen) = server(true, Then::Stay).await;
    let judge = Says::new(false);
    let Err(e) = connect(reach(port).await, options(port, PASSWORD), &judge).await else {
        panic!("a refused certificate was used")
    };
    assert!(matches!(e, Error::HostKey(_)), "{e:?}");
    assert_eq!(judge.asked().len(), 1);
    // The server never got as far as a session: the sign-in was not started.
    assert_eq!(saw(&mut seen).await, Seen::Gone);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_trusted_refuses_a_certificate_the_system_does_not_know() {
    let (port, _seen) = server(true, Then::Stay).await;
    let Err(e) = connect(reach(port).await, options(port, PASSWORD), &OnlyTrusted).await else {
        panic!("an unknown certificate was used")
    };
    assert!(matches!(e, Error::HostKey(_)), "{e:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_nla_is_refused_when_nla_is_required() {
    let (port, _seen) = server(false, Then::Stay).await;
    let mut o = options(port, PASSWORD);
    o.require_nla = true;
    let judge = Says::new(true);
    let Err(e) = connect(reach(port).await, o, &judge).await else { panic!("a server without NLA was used") };
    assert!(matches!(e, Error::Connect(_) | Error::Denied(_)), "{e:?}");
    // It was refused while agreeing on the protection: no certificate, no sign-in.
    assert!(judge.asked().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_nla_is_said_to_be_one() {
    let (port, mut seen) = server(false, Then::Stay).await;
    let (remote, mut events) =
        connect(reach(port).await, options(port, PASSWORD), &Says::new(true)).await.unwrap();
    let security = remote.security();
    assert_eq!(security.nla, Some(false));
    assert_eq!(security.exposure, Exposure::Encrypted);
    assert_eq!(saw(&mut seen).await, Seen::Running);
    remote.close();
    while next(&mut events).await != RemoteEvent::Closed(None) {}
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_vanishes_closes_the_session_with_a_reason() {
    let (port, _seen) = server(true, Then::Vanish).await;
    let (_remote, mut events) =
        connect(reach(port).await, options(port, PASSWORD), &Says::new(true)).await.unwrap();
    loop {
        match next(&mut events).await {
            RemoteEvent::Closed(why) => {
                assert!(why.is_some(), "a lost connection has a reason");
                break;
            }
            RemoteEvent::Changed => {}
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_screen_larger_than_allowed_is_refused() {
    let (port, _seen) = server(true, Then::Stay).await;
    let mut o = options(port, PASSWORD);
    o.max_pixels = 100;
    let Err(e) = connect(reach(port).await, o, &Says::new(true)).await else { panic!("too large a screen") };
    assert!(matches!(e, Error::Protocol(_)), "{e:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn input_is_refused_once_the_session_is_over() {
    let (port, _seen) = server(true, Then::Vanish).await;
    let (remote, mut events) =
        connect(reach(port).await, options(port, PASSWORD), &Says::new(true)).await.unwrap();
    while !matches!(next(&mut events).await, RemoteEvent::Closed(_)) {}
    // Nothing takes input any more: it is refused, however much there is, and nothing piles up.
    let refused = (0..session::QUEUE * 2).filter(|_| remote.send(Input::Refresh).is_err()).count();
    assert!(refused >= session::QUEUE, "{refused}");
}

#[tokio::test(flavor = "multi_thread")]
async fn bytes_that_are_not_rdp_end_the_attempt() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let _ = stream.write_all(&[0xff; 64]).await;
            let _ = stream.shutdown().await;
        }
    });
    let judge = Says::new(true);
    let Err(e) = connect(reach(port).await, options(port, PASSWORD), &judge).await else {
        panic!("nonsense accepted")
    };
    assert!(matches!(e, Error::Connect(_) | Error::Protocol(_)), "{e:?}");
    assert!(judge.asked().is_empty());
}
