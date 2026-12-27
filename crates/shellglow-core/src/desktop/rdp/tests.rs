// SPDX-License-Identifier: GPL-3.0-only
//! Sessions against a server in this process: IronRDP's own accepting side over real TCP and TLS, with a
//! picture sent the way a server sends one. Nothing here stands in for the protocol: the bytes are RDP.

use super::*;
use crate::desktop::keys::{Key, Mods, Pressed, Stroke};
use crate::desktop::{Desktop, Plan};
use crate::transfer::testing::{test_certificate, test_tls_acceptor};
use ironrdp_acceptor::{Acceptor, BeginResult};
use ironrdp_cliprdr::pdu::{
    Capabilities, ClipboardFormatId, ClipboardGeneralCapabilityFlags, ClipboardPdu, ClipboardProtocolVersion,
    FormatDataRequest, FormatListResponse,
};
use ironrdp_pdu::bitmap::{BitmapData, BitmapUpdateData, Compression};
use ironrdp_pdu::fast_path::{EncryptionFlags, FastPathHeader, FastPathUpdatePdu, Fragmentation, UpdateCode};
use ironrdp_pdu::gcc::ChannelName;
use ironrdp_pdu::geometry::InclusiveRectangle;
use ironrdp_pdu::input::MousePdu;
use ironrdp_pdu::input::fast_path::{FastPathInput, FastPathInputEvent, KeyboardFlags};
use ironrdp_pdu::input::mouse::PointerFlags;
use ironrdp_pdu::mcs::McsMessage;
use ironrdp_pdu::nego::SecurityProtocol;
use ironrdp_pdu::rdp::capability_sets::{self as caps, CapabilitySet};
use ironrdp_pdu::x224::X224;
use ironrdp_pdu::{Action, PduResult};
use ironrdp_svc::{SvcMessage, SvcProcessor, SvcServerProcessor, server_encode_svc_messages};
use std::collections::HashSet;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use zeroize::Zeroizing;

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
    /// Paints, and tells of all input as it came and of the text on the clipboard.
    Tell,
}

/// What the server saw of the client.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Seen {
    /// The session began.
    Running,
    Text(u16),
    Mouse(u16, u16),
    /// Input of any kind, as it came.
    Input(FastPathInputEvent),
    /// The text that was on the client's clipboard.
    Clipboard(String),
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

/// The clipboard at the server's end: whatever text is offered is asked for, as when someone pastes it there.
/// (IronRDP's own server end gives up at a message its client end sends.)
#[derive(Debug)]
struct Clip(mpsc::UnboundedSender<Seen>);

ironrdp_core::impl_as_any!(Clip);

impl SvcServerProcessor for Clip {}

impl SvcProcessor for Clip {
    fn channel_name(&self) -> ChannelName {
        ChannelName::from_static(b"cliprdr\0")
    }
    fn start(&mut self) -> PduResult<Vec<SvcMessage>> {
        let able = Capabilities::new(
            ClipboardProtocolVersion::V2,
            ClipboardGeneralCapabilityFlags::USE_LONG_FORMAT_NAMES,
        );
        Ok(vec![ClipboardPdu::Capabilities(able).into(), ClipboardPdu::MonitorReady.into()])
    }
    fn process(&mut self, payload: &[u8]) -> PduResult<Vec<SvcMessage>> {
        let mut answer = Vec::new();
        match ironrdp_core::decode::<ClipboardPdu<'_>>(payload).unwrap() {
            ClipboardPdu::FormatList(offered) => {
                answer.push(ClipboardPdu::FormatListResponse(FormatListResponse::Ok).into());
                let format = ClipboardFormatId::CF_UNICODETEXT;
                if offered.get_formats(true)?.iter().any(|f| f.id() == format) {
                    answer.push(ClipboardPdu::FormatDataRequest(FormatDataRequest { format }).into());
                }
            }
            ClipboardPdu::FormatDataResponse(text) => {
                let _ = self.0.send(Seen::Clipboard(text.to_unicode_string().unwrap()));
            }
            _ => {}
        }
        Ok(answer)
    }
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
    if then == Then::Tell {
        acceptor.attach_static_channel(Clip(seen.clone()));
    }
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
    let Ok((mut framed, result)) = ironrdp_acceptor::accept_finalize(framed, &mut acceptor).await else {
        let _ = seen.send(Seen::Gone);
        return;
    };
    let _ = seen.send(Seen::Running);
    // Pure red, in the five-six-five bits a 16-bit picture has.
    let (stream, _) = framed.get_inner_mut();
    stream.write_all(&square(0xF800)).await.unwrap();
    let (mut channels, me) = (result.static_channels, result.user_channel_id);
    for (_, channel, id) in channels.iter_mut() {
        // One the client didn't ask for has no number.
        let Some(id) = id else { continue };
        let hello = server_encode_svc_messages(channel.start().unwrap(), id, me).unwrap();
        stream.write_all(&hello).await.unwrap();
    }
    stream.flush().await.unwrap();
    if then == Then::Vanish {
        return;
    }
    while let Ok((action, bytes)) = framed.read_pdu().await {
        if action != Action::FastPath {
            let message = ironrdp_core::decode::<X224<McsMessage<'_>>>(&bytes);
            let Ok(X224(McsMessage::SendDataRequest(data))) = message else { continue };
            let Some(channel) = channels.get_by_channel_id_mut(data.channel_id) else { continue };
            let answer = channel.process(&data.user_data).unwrap();
            let answer = server_encode_svc_messages(answer, data.channel_id, me).unwrap();
            let (stream, _) = framed.get_inner_mut();
            stream.write_all(&answer).await.unwrap();
            stream.flush().await.unwrap();
            continue;
        }
        let Ok(input) = ironrdp_core::decode::<FastPathInput>(&bytes) else { continue };
        for event in input.0 {
            let _ = match event {
                event if then == Then::Tell => seen.send(Seen::Input(event)),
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

// ---- what is typed, and what arrives ----

/// What the keys of three keyboards type, and what of it arrived in a real session: the file says how.
const KEYBOARDS: &str = include_str!("../../../../../tests/fixtures/rdp/keyboards.txt");

/// The characters in it that no key of a US keyboard types.
const NOT_ON_US: &str = "ßüöä§ÜÖÄ€ẞ«çº»Çª£½é";

/// The rows of the file: keyboard, held, typed, arrived.
fn recorded() -> Vec<[&'static str; 4]> {
    let rows = KEYBOARDS.lines().filter(|l| !l.starts_with("# "));
    rows.map(|l| l.split('\t').collect::<Vec<_>>().try_into().unwrap())
        .map(|row: [&str; 4]| row.map(|text| if text == "-" { "" } else { text }))
        .collect()
}

/// What a US keyboard types with each key alone, and in the same place below it what that key types with Shift.
/// The last three are `*` and `+` of the number pad, which types no plus with Shift, and the key European
/// keyboards have beside the left Shift.
const ALONE: &str = "1234567890-=qwertyuiop[]asdfghjkl;'`\\zxcvbnm,./*+<";
const SHIFTED: &str = "!@#$%^&*()_+QWERTYUIOP{}ASDFGHJKL:\"~|ZXCVBNM<>?*\0>";

/// A server that can only press keys, as xrdp 0.10.1 does for a character: it looks for it among what the keys
/// type alone and presses that key, whatever is held; then among what they type with Shift, which it presses and
/// lets go of around the key. A character it finds nowhere is dropped.
#[derive(Default)]
struct Lookup {
    /// Keys held down, by scancode and whether it is an extended one.
    down: HashSet<(u8, bool)>,
    caps: bool,
    typed: String,
}

impl Lookup {
    fn shift(&self) -> bool {
        self.down.contains(&(0x2a, false)) || self.down.contains(&(0x36, false))
    }
    fn press(&mut self, place: usize) {
        // With Ctrl or Alt held a key is a shortcut.
        if self.down.iter().any(|(code, _)| matches!(code, 0x1d | 0x38)) {
            return;
        }
        let alone = ALONE.chars().nth(place).unwrap();
        let shifted = self.shift() != (self.caps && alone.is_ascii_alphabetic());
        let c = if shifted { SHIFTED.chars().nth(place).unwrap() } else { alone };
        self.typed.extend((c != '\0').then_some(c));
    }
    fn hear(&mut self, event: &FastPathInputEvent) {
        match event {
            FastPathInputEvent::UnicodeKeyboardEvent(flags, unit) => {
                let c = char::from_u32((*unit).into()).unwrap();
                let place = |row: &str| row.chars().position(|r| r == c);
                let down = !flags.contains(KeyboardFlags::RELEASE);
                match (place(ALONE), place(SHIFTED)) {
                    (Some(at), _) if down => self.press(at),
                    (None, Some(at)) if down => {
                        self.down.insert((0x2a, false));
                        self.press(at);
                    }
                    (None, Some(_)) => {
                        self.down.remove(&(0x2a, false));
                    }
                    _ => {}
                }
            }
            FastPathInputEvent::KeyboardEvent(flags, code) => {
                let key = (*code, flags.contains(KeyboardFlags::EXTENDED));
                if flags.contains(KeyboardFlags::RELEASE) {
                    self.down.remove(&key);
                    return;
                }
                self.down.insert(key);
                match key {
                    (0x3a, false) => self.caps = !self.caps,
                    (0x4b, true) if self.shift() => self.typed.push_str("[Shift+Left]"),
                    (0x4b, true) => self.typed.push_str("[Left]"),
                    _ => {}
                }
            }
            other => panic!("{other:?}"),
        }
    }
}

/// A desktop of this kind with a session on the server, and what the session tells it.
async fn desk(port: u16, kind: Kind) -> (Arc<Desktop>, mpsc::Receiver<RemoteEvent>) {
    session_of(kind, reach(port).await, options(port, PASSWORD)).await
}

async fn session_of(
    kind: Kind,
    stream: BoxStream,
    mut o: RdpOptions,
) -> (Arc<Desktop>, mpsc::Receiver<RemoteEvent>) {
    o.clipboard = Clipboard::Both;
    let mut plan = Plan::new(kind);
    plan.resolution = Some((o.width, o.height));
    (plan.clipboard, plan.clipboard_most) = (Clipboard::Both, Clipboard::Both);
    let d = Desktop::new("d", "h", "t", plan, (o.width, o.height, 100), Arc::new(|_, _| {})).unwrap();
    let (remote, events) = connect(stream, o, &Says::new(true)).await.unwrap();
    d.attach(remote);
    (d, events)
}

const SHIFT: Mods = Mods { ctrl: false, alt: false, shift: true, meta: false };

/// A key or a character going down and coming up.
fn tap(d: &Desktop, what: Pressed, mods: Mods) {
    d.key(what, true, mods);
    d.key(what, false, mods);
}

/// All input that arrived until now. Scroll Lock marks the end: nothing here presses it for itself.
async fn arrived(d: &Desktop, seen: &mut mpsc::UnboundedReceiver<Seen>) -> Vec<FastPathInputEvent> {
    tap(d, Pressed::Key(Key::ScrollLock), Mods::default());
    let mut all = Vec::new();
    loop {
        match saw(seen).await {
            Seen::Input(FastPathInputEvent::KeyboardEvent(flags, 0x46)) => {
                if flags.contains(KeyboardFlags::RELEASE) {
                    return all;
                }
            }
            Seen::Input(event) => all.push(event),
            _ => {}
        }
    }
}

/// What the server makes of all that arrived until now, starting with nothing held.
async fn looked_up(d: &Desktop, seen: &mut mpsc::UnboundedReceiver<Seen>) -> Lookup {
    let mut server = Lookup::default();
    arrived(d, seen).await.iter().for_each(|event| server.hear(event));
    server
}

/// Types a row as it was recorded: each key by itself, with the one held for it.
fn type_row(d: &Desktop, held: &str, typed: &str) {
    let (key, mods) = match held {
        "Shift" => (Some(Key::Shift), SHIFT),
        "AltGr" => (Some(Key::AltGr), Mods::default()),
        _ => (None, Mods::default()),
    };
    for c in typed.chars() {
        key.inspect(|k| d.key(Pressed::Key(*k), true, mods));
        tap(d, Pressed::Char(c), mods);
        key.inspect(|k| d.key(Pressed::Key(*k), false, Mods::default()));
    }
}

/// Types the recorded keyboards on a desktop of this kind. Says what arrived where it isn't what `right` makes
/// of the row.
async fn type_keyboards(kind: Kind, right: impl Fn(&str, &str) -> String) -> Vec<String> {
    let (port, mut seen) = server(true, Then::Tell).await;
    let (d, _events) = desk(port, kind).await;
    let mut wrong = Vec::new();
    for [keyboard, held, typed, arrived] in recorded() {
        type_row(&d, held, typed);
        let server = looked_up(&d, &mut seen).await;
        assert!(server.down.is_empty(), "{keyboard} {held}: {:?} stay down", server.down);
        let right = right(typed, arrived);
        if server.typed != right {
            wrong.push(format!("{keyboard} {held}: {typed} came as {}, not {right}", server.typed));
        }
    }
    wrong
}

#[tokio::test(flavor = "multi_thread")]
async fn a_character_arrives_as_it_was_typed_or_not_at_all() {
    let on_us = |typed: &str, _: &str| typed.chars().filter(|c| !NOT_ON_US.contains(*c)).collect();
    let wrong = type_keyboards(Kind::Rdp, on_us).await;
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The server above is a stand-in, so it is held against the real one: given the keys as they were sent when the
/// file was recorded, with Shift held there (as VNC still sends them), it types what was recorded.
#[tokio::test(flavor = "multi_thread")]
async fn the_server_that_looks_characters_up_does_what_was_recorded() {
    let wrong = type_keyboards(Kind::Vnc, |_, arrived| arrived.into()).await;
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn shift_and_an_arrow_key_select_right_after_typing_with_shift() {
    let (port, mut seen) = server(true, Then::Tell).await;
    let (d, _events) = desk(port, Kind::Rdp).await;
    for held in [&[Key::Shift][..], &[Key::ShiftRight], &[Key::Shift, Key::ShiftRight]] {
        held.iter().for_each(|k| d.key(Pressed::Key(*k), true, SHIFT));
        "A+<".chars().for_each(|c| tap(&d, Pressed::Char(c), SHIFT));
        // Selecting with Shift and an arrow key, right after typing with it.
        tap(&d, Pressed::Key(Key::Left), SHIFT);
        held.iter().for_each(|k| d.key(Pressed::Key(*k), false, Mods::default()));
        tap(&d, Pressed::Key(Key::Left), Mods::default());
        let server = looked_up(&d, &mut seen).await;
        assert_eq!(server.typed, "A+<[Shift+Left][Left]", "{held:?}");
        assert!(server.down.is_empty(), "{held:?}: {:?} stay down", server.down);
    }
}

/// A session that is far behind refuses what is done until it catches up. When a character is lost by that, and with
/// it that Shift comes up for it, the characters after it still arrive as they are typed.
#[tokio::test]
async fn a_character_arrives_as_it_was_typed_after_the_session_was_far_behind() {
    let (port, mut seen) = server(true, Then::Tell).await;
    let (d, _events) = desk(port, Kind::Rdp).await;
    d.key(Pressed::Key(Key::Shift), true, SHIFT);
    tap(&d, Pressed::Key(Key::Left), SHIFT);
    // The session has no turn until this waits, so its queue fills up.
    (0..session::QUEUE).for_each(|_| d.pointer(30, 20, 0));
    tap(&d, Pressed::Char('A'), SHIFT);
    // It has caught up when a move to another place arrives. There is room for one each time a hundred have arrived,
    // and so few don't fill the queue again.
    let mut server = Lookup::default();
    for arrived in 1.. {
        if arrived % 100 == 0 {
            d.pointer(40, 20, 0);
        }
        match saw(&mut seen).await {
            Seen::Input(FastPathInputEvent::MouseEvent(m)) if m.x_position == 40 => break,
            Seen::Input(FastPathInputEvent::MouseEvent(_)) => {}
            Seen::Input(event) => server.hear(&event),
            _ => {}
        }
    }
    d.key(Pressed::Key(Key::Shift), false, Mods::default());
    tap(&d, Pressed::Char('b'), Mods::default());
    let keys = |event: &&FastPathInputEvent| !matches!(event, FastPathInputEvent::MouseEvent(_));
    arrived(&d, &mut seen).await.iter().filter(keys).for_each(|event| server.hear(event));
    assert_eq!(server.typed, "[Shift+Left]b");
    assert!(server.down.is_empty(), "{:?} stay down", server.down);
}

/// Windows counts how often Shift goes down, a character sent as text doesn't start the count again, and after five
/// times it asks about Sticky Keys, in front of what is being typed into. Seen on Windows 11.
#[tokio::test(flavor = "multi_thread")]
async fn typing_with_shift_sends_the_characters_and_no_key() {
    let (port, mut seen) = server(true, Then::Tell).await;
    let (d, _events) = desk(port, Kind::Rdp).await;
    // Held for all of them, then pressed for each.
    d.key(Pressed::Key(Key::Shift), true, SHIFT);
    "HELLO".chars().for_each(|c| tap(&d, Pressed::Char(c), SHIFT));
    d.key(Pressed::Key(Key::Shift), false, Mods::default());
    type_row(&d, "Shift", "WORLD");
    let typed = "HELLOWORLD".encode_utf16().flat_map(|unit| {
        [KeyboardFlags::empty(), KeyboardFlags::RELEASE]
            .map(|flags| FastPathInputEvent::UnicodeKeyboardEvent(flags, unit))
    });
    assert_eq!(arrived(&d, &mut seen).await, typed.collect::<Vec<_>>());
}

/// Both Shift keys lock capitals or change the layout on some computers, which have to see them held together for it.
#[tokio::test(flavor = "multi_thread")]
async fn both_shift_keys_arrive_together_right_after_one_has_typed() {
    let (port, mut seen) = server(true, Then::Tell).await;
    let (d, _events) = desk(port, Kind::Rdp).await;
    let (left, right) = ((Key::Shift, 0x2a), (Key::ShiftRight, 0x36));
    let (down, up) = (KeyboardFlags::empty(), KeyboardFlags::RELEASE);
    for (one, other) in [(left, right), (right, left)] {
        for (first, last) in [(one, other), (other, one)] {
            d.key(Pressed::Key(one.0), true, SHIFT);
            tap(&d, Pressed::Char('A'), SHIFT);
            d.key(Pressed::Key(other.0), true, SHIFT);
            d.key(Pressed::Key(first.0), false, SHIFT);
            d.key(Pressed::Key(last.0), false, Mods::default());
            let typed = [down, up].map(|flags| FastPathInputEvent::UnicodeKeyboardEvent(flags, 'A' as u16));
            let keys = [(one, down), (other, down), (first, up), (last, up)]
                .map(|((_, code), flags)| FastPathInputEvent::KeyboardEvent(flags, code));
            let expected: Vec<_> = typed.into_iter().chain(keys).collect();
            assert_eq!(arrived(&d, &mut seen).await, expected, "{:?} first, {:?} up first", one.0, first.0);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn caps_lock_does_not_change_a_character_a_second_time() {
    let (port, mut seen) = server(true, Then::Tell).await;
    let (d, _events) = desk(port, Kind::Rdp).await;
    tap(&d, Pressed::Key(Key::CapsLock), Mods::default());
    // With Caps Lock on here, the key types a capital, and a small letter with Shift.
    tap(&d, Pressed::Char('A'), Mods::default());
    d.key(Pressed::Key(Key::Shift), true, SHIFT);
    tap(&d, Pressed::Char('a'), SHIFT);
    d.key(Pressed::Key(Key::Shift), false, Mods::default());
    let server = looked_up(&d, &mut seen).await;
    assert_eq!((server.typed.as_str(), server.caps), ("Aa", false));
}

#[tokio::test(flavor = "multi_thread")]
async fn buttons_the_wheel_shortcuts_and_the_clipboard_arrive() {
    let (port, mut seen) = server(true, Then::Tell).await;
    let (d, _events) = desk(port, Kind::Rdp).await;

    let at = |flags, units| {
        FastPathInputEvent::MouseEvent(MousePdu {
            flags,
            number_of_wheel_rotation_units: units,
            x_position: 30,
            y_position: 20,
        })
    };
    use PointerFlags as P;
    for (button, flag) in [(1, P::LEFT_BUTTON), (2, P::MIDDLE_BUTTON_OR_WHEEL), (4, P::RIGHT_BUTTON)] {
        d.pointer(30, 20, button);
        d.pointer(30, 20, 0);
        assert_eq!(
            arrived(&d, &mut seen).await,
            [at(P::MOVE, 0), at(flag | P::DOWN, 0), at(P::MOVE, 0), at(flag, 0)],
            "button {button}"
        );
    }

    d.wheel(30, 20, 1, 0);
    d.wheel(30, 20, -2, 0);
    d.wheel(30, 20, 0, 1);
    // A turn down is -120 in nine bits. IronRDP reads the lowest eight of them, 136, and then the sign.
    let down = at(P::VERTICAL_WHEEL | P::WHEEL_NEGATIVE, 120 - 256);
    assert_eq!(
        arrived(&d, &mut seen).await,
        [at(P::VERTICAL_WHEEL, 120), down.clone(), down, at(P::HORIZONTAL_WHEEL, 120)]
    );

    // Ctrl+Shift+C: the keys themselves, Shift with them.
    let both = Mods { ctrl: true, ..SHIFT };
    d.key(Pressed::Key(Key::Control), true, both);
    d.key(Pressed::Key(Key::Shift), true, both);
    tap(&d, Pressed::Char('C'), both);
    d.key(Pressed::Key(Key::Shift), false, both);
    d.key(Pressed::Key(Key::Control), false, both);
    tap(&d, Pressed::Key(Key::Left), Mods::default());
    let (down, up, extended) = (KeyboardFlags::empty(), KeyboardFlags::RELEASE, KeyboardFlags::EXTENDED);
    let keys = [
        (down, 0x1d),
        (down, 0x2a),
        (down, 0x2e),
        (up, 0x2e),
        (up, 0x2a),
        (up, 0x1d),
        (extended, 0x4b),
        (extended | up, 0x4b),
    ];
    assert_eq!(
        arrived(&d, &mut seen).await,
        keys.map(|(flags, code)| FastPathInputEvent::KeyboardEvent(flags, code))
    );

    // Shift and a click, to select as far as there: Shift is pressed first, also right after typing with it.
    d.key(Pressed::Key(Key::Shift), true, SHIFT);
    tap(&d, Pressed::Char('A'), SHIFT);
    d.pointer(30, 20, 1);
    d.pointer(30, 20, 0);
    d.key(Pressed::Key(Key::Shift), false, Mods::default());
    let typed = |flags| FastPathInputEvent::UnicodeKeyboardEvent(flags, 'A' as u16);
    let shift = |flags| FastPathInputEvent::KeyboardEvent(flags, 0x2a);
    let button = |flags| at(P::LEFT_BUTTON | flags, 0);
    assert_eq!(
        arrived(&d, &mut seen).await,
        [
            typed(down),
            typed(up),
            shift(down),
            at(P::MOVE, 0),
            button(P::DOWN),
            at(P::MOVE, 0),
            button(P::empty()),
            shift(up),
        ]
    );

    // Only looking: nothing of it arrives.
    d.set_view_only(true);
    d.key(Pressed::Key(Key::Shift), true, SHIFT);
    tap(&d, Pressed::Char('+'), SHIFT);
    d.key(Pressed::Key(Key::Shift), false, SHIFT);
    d.pointer(30, 20, 1);
    d.wheel(30, 20, 1, 0);
    d.set_view_only(false);
    assert_eq!(arrived(&d, &mut seen).await, []);

    // What a US keyboard lacks can still be pasted.
    d.copy_to_remote(Zeroizing::new("ß, é and €".into())).unwrap();
    assert_eq!(saw(&mut seen).await, Seen::Clipboard("ß, é and €".into()));
}

/// The recorded keyboards on a real server, in whose session a program copies each line typed there:
/// docs/testing.md says how to set one up.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a real RDP server: see docs/testing.md"]
async fn a_real_server_gets_each_character_as_typed_or_not_at_all() {
    let given =
        |name| std::env::var(name).unwrap_or_else(|_| panic!("{name} isn't set: see docs/testing.md"));
    let address = given("SHELLGLOW_RDP_SERVER");
    let (host, _) = address.rsplit_once(':').expect("the server and its port");
    let password = Secret::new(given("SHELLGLOW_RDP_PASSWORD"));
    let o = RdpOptions::new(host, &given("SHELLGLOW_RDP_USER"), password);
    let stream = Box::new(TcpStream::connect(&address).await.unwrap());
    let (d, mut events) = session_of(Kind::Rdp, stream, o).await;
    // On Windows, text copied in the first moments of a session sometimes never comes, and then none after it does.
    tokio::time::sleep(Duration::from_secs(3)).await;

    // Windows takes every character, a US keyboard's or not: nothing may be missing there.
    let exactly = std::env::var_os("SHELLGLOW_RDP_EXACTLY").is_some();
    // Each line starts with its number, so one that comes late isn't taken for another. Line 0 is empty, and
    // is typed until the session has started and answers.
    let rows = [["The session has started", "", "", ""]].into_iter().chain(recorded());
    let mut wrong = Vec::new();
    for (n, [keyboard, held, typed, _]) in rows.enumerate() {
        let number = format!("{n} ");
        let mut tries = if n == 0 { 60 } else { 1 };
        let arrived = loop {
            type_row(&d, "", &number);
            type_row(&d, held, typed);
            tap(&d, Pressed::Key(Key::Enter), Mods::default());
            let copied = async {
                loop {
                    if let RemoteEvent::Clipboard(line) = events.recv().await.expect("the session goes on")
                        && let Some(arrived) = line.strip_prefix(&number)
                    {
                        return arrived.to_string();
                    }
                }
            };
            let wait = Duration::from_secs(if n == 0 { 1 } else { 10 });
            if let Ok(arrived) = tokio::time::timeout(wait, copied).await {
                break arrived;
            }
            tries -= 1;
            assert!(tries > 0, "line {n} wasn't copied there: is the program in front?");
        };
        println!("{keyboard} {held}: {typed} came as {arrived}");
        let mut left = arrived.chars().peekable();
        let fits = |c| left.next_if_eq(&c).is_some() || !exactly && NOT_ON_US.contains(c);
        if !typed.chars().all(fits) || left.next().is_some() {
            wrong.push(format!("{keyboard} {held}"));
        }
    }
    d.close();
    assert!(wrong.is_empty(), "changed or missing in {wrong:?}");
}
