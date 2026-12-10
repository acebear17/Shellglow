// SPDX-License-Identifier: GPL-3.0-only
//! Sessions against a scripted server.

use super::*;
use crate::transfer::testing::{test_tls, test_tls_acceptor};
use flate2::{Compress, Compression, FlushCompress};
use tokio::io::DuplexStream;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

/// Builds messages.
#[derive(Default)]
struct Msg(Vec<u8>);

impl Msg {
    fn u8(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    fn u16s(mut self, list: &[u16]) -> Self {
        list.iter().for_each(|v| self.0.extend(v.to_be_bytes()));
        self
    }
    fn u32(mut self, v: u32) -> Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    fn raw(mut self, v: &[u8]) -> Self {
        self.0.extend(v);
        self
    }
    /// Three-byte pixels.
    fn short(self, colour: [u8; 4]) -> Self {
        self.raw(&colour[..3])
    }
    fn updates(count: u16) -> Self {
        Self::default().u8(0).u8(0).u16s(&[count])
    }
    fn rect(self, place: [u16; 4], encoding: i32) -> Self {
        self.u16s(&place).u32(encoding as u32)
    }
}

async fn read(s: &mut (impl AsyncRead + Unpin), len: usize) -> Vec<u8> {
    let mut out = vec![0; len];
    s.read_exact(&mut out).await.unwrap();
    out
}

async fn send(s: &mut (impl AsyncWriteExt + Unpin), data: &[u8]) {
    s.write_all(data).await.unwrap();
    s.flush().await.unwrap();
}

fn screen(width: u16, height: u16) -> Vec<u8> {
    Msg::default().u16s(&[width, height]).raw(&[0; 16]).u32(4).raw(b"desk").0
}

/// After signing in: the client's settings and its first request.
async fn begin(s: &mut (impl AsyncRead + AsyncWriteExt + Unpin), width: u16, height: u16) {
    assert_eq!(read(s, 1).await, [1], "shared");
    send(s, &screen(width, height)).await;
    let settings = read(s, 20 + 44).await;
    assert_eq!(settings[..8], [0, 0, 0, 0, 32, 24, 0, 1]);
    assert_eq!(settings[20..24], [2, 0, 0, 10]);
    assert_eq!(read(s, 10).await, update_request(false, (width, height)));
}

async fn no_password(s: &mut DuplexStream) {
    send(s, b"RFB 003.008\n").await;
    assert_eq!(read(s, 12).await, b"RFB 003.008\n");
    send(s, &[1, 1]).await;
    assert_eq!(read(s, 1).await, [1]);
    send(s, &[0; 4]).await;
}

type Connected = (VncSession, mpsc::Receiver<VncEvent>);

fn options() -> VncOptions {
    VncOptions { timeout: Duration::from_secs(5), ..VncOptions::new("localhost") }
}

async fn connect(stream: DuplexStream, o: VncOptions) -> Result<Connected> {
    VncSession::connect(Box::new(stream), o).await
}

/// A session with a screen of this size, and the server's end of it.
async fn session(
    width: u16,
    height: u16,
    o: VncOptions,
) -> (VncSession, mpsc::Receiver<VncEvent>, DuplexStream) {
    let (client, mut server) = tokio::io::duplex(1 << 20);
    let (connected, ()) = tokio::join!(connect(client, o), async {
        no_password(&mut server).await;
        begin(&mut server, width, height).await;
    });
    let (session, events) = connected.unwrap();
    (session, events, server)
}

async fn next(events: &mut mpsc::Receiver<VncEvent>) -> VncEvent {
    tokio::time::timeout(Duration::from_secs(5), events.recv()).await.unwrap().unwrap()
}

fn at(f: &Frame, x: usize, y: usize) -> [u8; 4] {
    let i = (y * usize::from(f.width) + x) * 4;
    f.rgba[i..i + 4].try_into().unwrap()
}

fn all(f: &Frame) -> Vec<[u8; 4]> {
    f.rgba.as_chunks::<4>().0.to_vec()
}

/// Draws one rectangle over the whole screen and returns the pixels.
async fn draw(width: u16, height: u16, encoding: i32, data: &[u8]) -> std::result::Result<Frame, String> {
    let (s, mut events, mut server) = session(width, height, options()).await;
    let message = Msg::updates(1).rect([0, 0, width, height], encoding).raw(data);
    send(&mut server, &message.0).await;
    match next(&mut events).await {
        VncEvent::Damage(d) => {
            assert_eq!(d, [Rect { x: 0, y: 0, width, height }]);
            Ok(s.frame())
        }
        VncEvent::Closed(why) => Err(why.unwrap()),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn raw_and_copied_areas_are_drawn_and_more_is_asked_for() {
    let (s, mut events, mut server) = session(3, 3, options()).await;
    assert_eq!((s.name(), s.is_encrypted()), ("desk", false));
    assert_eq!(all(&s.frame()), [BLACK; 9]);
    // The unused byte of a pixel may be anything.
    let update = Msg::updates(1).rect([1, 0, 2, 1], decode::RAW).raw(&[255, 0, 0, 7, 0, 255, 0, 0]);
    send(&mut server, &update.0).await;
    assert_eq!(next(&mut events).await, VncEvent::Damage(vec![Rect { x: 1, y: 0, width: 2, height: 1 }]));
    assert_eq!(read(&mut server, 10).await, update_request(true, (3, 3)));
    let f = s.frame();
    assert_eq!([at(&f, 0, 0), at(&f, 1, 0), at(&f, 2, 0)], [BLACK, RED, GREEN]);
    // Copying onto itself, one row further down, twice in one update.
    let update = Msg::updates(2)
        .rect([0, 1, 3, 2], decode::COPY_RECT)
        .u16s(&[0, 0])
        .rect([0, 0, 2, 1], decode::COPY_RECT)
        .u16s(&[1, 0]);
    send(&mut server, &update.0).await;
    next(&mut events).await;
    assert_eq!(all(&s.frame()), [RED, GREEN, GREEN, BLACK, RED, GREEN, BLACK, BLACK, BLACK]);
    assert_eq!(s.with_frame(|f| f.width), 3);
}

#[tokio::test]
async fn rre_and_hextile() {
    let rre = Msg::default().u32(2).raw(&RED).raw(&GREEN).u16s(&[1, 0, 1, 2]).raw(&BLUE).u16s(&[0, 1, 1, 1]);
    let f = draw(3, 2, decode::RRE, &rre.0).await.unwrap();
    assert_eq!(all(&f), [RED, GREEN, RED, BLUE, GREEN, RED]);
    let outside = Msg::default().u32(1).raw(&RED).raw(&GREEN).u16s(&[2, 0, 2, 1]);
    assert!(draw(3, 2, decode::RRE, &outside.0).await.is_err());

    // 18 x 2: a tile with parts, then a raw tile that is two wide.
    let hextile = Msg::default()
        .u8(2 | 4 | 8)
        .raw(&RED)
        .raw(&GREEN)
        .u8(1)
        .raw(&[0x11, 0x20])
        .u8(1)
        .raw(&[BLUE, BLUE, GREEN, GREEN].concat());
    let f = draw(18, 2, decode::HEXTILE, &hextile.0).await.unwrap();
    assert_eq!([at(&f, 0, 0), at(&f, 1, 1), at(&f, 3, 1), at(&f, 4, 1)], [RED, GREEN, GREEN, RED]);
    assert_eq!([at(&f, 16, 0), at(&f, 17, 1)], [BLUE, GREEN]);
    // Coloured parts, and a background kept from the tile before.
    let hextile = Msg::default().u8(2).raw(&RED).u8(8 | 16).u8(1).raw(&BLUE).raw(&[0x00, 0x00]);
    let f = draw(17, 1, decode::HEXTILE, &hextile.0).await.unwrap();
    assert_eq!([at(&f, 15, 0), at(&f, 16, 0)], [RED, BLUE]);
}

/// Every kind of tile, for a 4 x 2 screen.
fn tile_kinds() -> Vec<(Vec<u8>, [[u8; 4]; 8])> {
    let m = Msg::default;
    let mut raw = m().u8(0);
    for c in [RED, GREEN, BLUE, RED, GREEN, BLUE, RED, GREEN] {
        raw = raw.short(c);
    }
    vec![
        (raw.0, [RED, GREEN, BLUE, RED, GREEN, BLUE, RED, GREEN]),
        (m().u8(1).short(BLUE).0, [BLUE; 8]),
        (
            m().u8(2).short(RED).short(GREEN).raw(&[0b0110_0000, 0b1000_0000]).0,
            [RED, GREEN, GREEN, RED, GREEN, RED, RED, RED],
        ),
        (
            m().u8(3).short(RED).short(GREEN).short(BLUE).raw(&[0b0001_1000, 0b1010_1010]).0,
            [RED, GREEN, BLUE, RED, BLUE, BLUE, BLUE, BLUE],
        ),
        (m().u8(128).short(RED).u8(2).short(BLUE).u8(4).0, [RED, RED, RED, BLUE, BLUE, BLUE, BLUE, BLUE]),
        (
            m().u8(130).short(RED).short(GREEN).raw(&[0, 129, 3, 0, 1, 1]).0,
            [RED, GREEN, GREEN, GREEN, GREEN, RED, GREEN, GREEN],
        ),
    ]
}

#[tokio::test]
async fn trle_tiles_of_every_kind() {
    for (data, expected) in tile_kinds() {
        assert_eq!(all(&draw(4, 2, decode::TRLE, &data).await.unwrap()), expected);
    }
    // Reusing the palette of the tile before, in both ways.
    let data = Msg::default()
        .u8(2)
        .short(RED)
        .short(GREEN)
        .raw(&[0xFF, 0xFF])
        .u8(127)
        .raw(&[0x00, 0x00])
        .u8(129)
        .raw(&[1]);
    let f = draw(33, 1, decode::TRLE, &data.0).await.unwrap();
    assert_eq!([at(&f, 0, 0), at(&f, 16, 0), at(&f, 32, 0)], [GREEN, RED, GREEN]);
    for broken in [vec![17], vec![128, 1, 2, 3, 255, 255], vec![130, 0, 0, 0, 0, 0, 0, 5]] {
        assert!(draw(4, 2, decode::TRLE, &broken).await.is_err(), "{broken:?}");
    }
}

struct Zipper(Compress);

impl Zipper {
    fn new() -> Self {
        Self(Compress::new(Compression::default(), true))
    }
    /// Compressed data with its length in front, continuing one stream.
    fn pack(&mut self, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() + 1024);
        self.0.compress_vec(data, &mut out, FlushCompress::Sync).unwrap();
        Msg::default().u32(out.len() as u32).raw(&out).0
    }
}

#[tokio::test]
async fn compressed_areas_continue_one_stream() {
    for (data, expected) in tile_kinds() {
        let packed = Zipper::new().pack(&data);
        assert_eq!(all(&draw(4, 2, decode::ZRLE, &packed).await.unwrap()), expected);
    }
    let (s, mut events, mut server) = session(4, 2, options()).await;
    let (mut zrle, mut zlib) = (Zipper::new(), Zipper::new());
    for colour in [RED, GREEN, BLUE] {
        let tile = Msg::default().u8(1).short(colour).0;
        let pixels: Vec<u8> = [colour; 4].concat();
        let update = Msg::updates(2)
            .rect([0, 0, 4, 2], decode::ZRLE)
            .raw(&zrle.pack(&tile))
            .rect([0, 1, 4, 1], decode::ZLIB)
            .raw(&zlib.pack(&pixels));
        send(&mut server, &update.0).await;
        assert!(matches!(next(&mut events).await, VncEvent::Damage(d) if d.len() == 2));
        assert_eq!(all(&s.frame()), [colour; 8]);
    }
}

#[tokio::test]
async fn new_sizes_pointers_and_open_ended_updates() {
    let (s, mut events, mut server) = session(2, 2, options()).await;
    let update = Msg::updates(0xFFFF)
        .rect([1, 0, 9, 2], decode::CURSOR)
        .raw(&[9; 9 * 2 * 4])
        .raw(&[0b1000_0000, 0b1000_0000, 0, 0])
        .rect([0, 0, 3, 1], decode::DESKTOP_SIZE)
        .rect([2, 0, 1, 1], decode::RAW)
        .raw(&GREEN)
        .rect([0, 0, 0, 0], decode::LAST_RECT);
    send(&mut server, &update.0).await;
    let VncEvent::Cursor(c) = next(&mut events).await else { panic!() };
    assert_eq!((c.hot_x, c.hot_y, c.width, c.height), (1, 0, 9, 2));
    let alpha: Vec<u8> = c.rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    assert_eq!(alpha[..9], [255, 0, 0, 0, 0, 0, 0, 0, 255]);
    assert!(alpha[9..].iter().all(|a| *a == 0));
    assert_eq!(next(&mut events).await, VncEvent::Resized { width: 3, height: 1 });
    assert!(matches!(next(&mut events).await, VncEvent::Damage(_)));
    assert_eq!(all(&s.frame()), [BLACK, BLACK, GREEN]);
    assert_eq!(read(&mut server, 10).await, update_request(false, (3, 1)), "everything, after a new size");
}

#[tokio::test]
async fn keys_pointer_and_clipboard_both_ways() {
    let (s, mut events, mut server) = session(100, 50, options()).await;
    s.send_key(0xFF0D, true).unwrap();
    assert_eq!(read(&mut server, 8).await, [4, 1, 0, 0, 0, 0, 0xFF, 0x0D]);
    s.send_pointer(500, 20, 1).unwrap();
    assert_eq!(read(&mut server, 6).await, [5, 1, 0, 99, 0, 20], "kept inside the screen");
    s.send_clipboard("é\r\n€").unwrap();
    assert_eq!(read(&mut server, 11).await, [6, 0, 0, 0, 0, 0, 0, 3, 0xE9, b'\n', b'?']);
    s.refresh().unwrap();
    assert_eq!(read(&mut server, 10).await, update_request(false, (100, 50)));
    // A colour table is ignored, and so is a huge clipboard.
    let table = Msg::default().u8(1).u8(0).u16s(&[0, 1]).raw(&[0; 6]);
    send(&mut server, &table.0).await;
    let huge =
        Msg::default().u8(3).raw(&[0; 3]).u32(MAX_CLIPBOARD as u32 + 1).raw(&vec![b'x'; MAX_CLIPBOARD + 1]);
    let text = Msg::default().u8(3).raw(&[0; 3]).u32(2).raw(&[b'a', 0xE9]).u8(2);
    send(&mut server, &huge.0).await;
    send(&mut server, &text.0).await;
    assert_eq!(next(&mut events).await, VncEvent::Clipboard("aé".into()));
    assert_eq!(next(&mut events).await, VncEvent::Bell);
    s.close();
    assert_eq!(server.read(&mut [0; 1]).await.unwrap_or(0), 0, "the connection ends");
}

#[tokio::test]
async fn view_only_sends_nothing() {
    let (s, _events, _server) = session(2, 2, VncOptions { view_only: true, ..options() }).await;
    assert!(matches!(s.send_key(65, true), Err(Error::Denied(_))));
    assert!(matches!(s.send_pointer(0, 0, 1), Err(Error::Denied(_))));
    assert!(matches!(s.send_clipboard("x"), Err(Error::Denied(_))));
    assert!(s.refresh().is_ok());
}

/// Runs a whole connection: the server script first, then the client's result.
async fn against<F: Future<Output = ()>>(
    o: VncOptions,
    script: impl FnOnce(DuplexStream) -> F,
) -> Result<Connected> {
    let (client, server) = tokio::io::duplex(1 << 16);
    let (result, ()) = tokio::join!(connect(client, o), script(server));
    result
}

#[tokio::test]
async fn passwords_in_every_version() {
    // The well-known key VNC uses for its password files gives a published answer.
    let key = String::from_utf8(vec![0x17, 0x52, 0x6b, 0x06, 0x23, 0x4e, 0x58, 0x07]).unwrap();
    let answer = [0xdb, 0xd8, 0x3c, 0xfd, 0x72, 0x7a, 0x14, 0x58].repeat(2);
    let with_password = || VncOptions { password: Some(Secret::new(key.clone())), ..options() };
    for (theirs, ours) in [
        (b"RFB 003.003\n", b"RFB 003.003\n"),
        (b"RFB 003.005\n", b"RFB 003.003\n"),
        (b"RFB 003.007\n", b"RFB 003.007\n"),
        (b"RFB 003.889\n", b"RFB 003.008\n"),
        (b"RFB 005.000\n", b"RFB 003.008\n"),
    ] {
        let script = async |mut s: DuplexStream| {
            send(&mut s, theirs).await;
            assert_eq!(read(&mut s, 12).await, ours);
            if ours == b"RFB 003.003\n" {
                send(&mut s, &[0, 0, 0, 2]).await;
            } else {
                send(&mut s, &[2, 1, 2]).await;
                assert_eq!(read(&mut s, 1).await, [2], "a password is preferred to none");
            }
            send(&mut s, b"passwordpassword").await;
            assert_eq!(read(&mut s, 16).await, answer);
            send(&mut s, &[0; 4]).await;
            begin(&mut s, 2, 2).await;
        };
        against(with_password(), script).await.unwrap();
    }
    let wrong = against(with_password(), async |mut s| {
        send(&mut s, b"RFB 003.008\n").await;
        read(&mut s, 12).await;
        send(&mut s, &[1, 2]).await;
        read(&mut s, 1).await;
        send(&mut s, &[0; 16]).await;
        read(&mut s, 16).await;
        send(&mut s, &Msg::default().u32(1).u32(4).raw(b"nope").0).await;
    });
    assert!(matches!(wrong.await, Err(Error::Auth(why)) if why == "nope"));
    let none = against(options(), async |mut s| {
        send(&mut s, b"RFB 003.008\n").await;
        read(&mut s, 12).await;
        send(&mut s, &[1, 2]).await;
    });
    assert!(matches!(none.await, Err(Error::Auth(_))));
    let refused = against(options(), async |mut s| {
        send(&mut s, b"RFB 003.008\n").await;
        read(&mut s, 12).await;
        send(&mut s, &Msg::default().u8(0).u32(8).raw(b"too many").0).await;
    });
    assert!(matches!(refused.await, Err(Error::Connect(why)) if why == "too many"));
    let other = against(options(), async |mut s| send(&mut s, b"SSH-2.0-Open").await);
    assert!(matches!(other.await, Err(Error::Protocol(_))));
}

#[tokio::test]
async fn what_others_on_the_way_could_see_is_told() {
    let (plain, _, _server) = session(2, 2, options()).await;
    assert_eq!(plain.exposure(), Exposure::Plain);
    assert!(!plain.is_encrypted());
    let o = VncOptions { password: Some(Secret::new("pw")), ..options() };
    let (with_password, _) = against(o, async |mut s| {
        send(&mut s, b"RFB 003.008\n").await;
        read(&mut s, 12).await;
        send(&mut s, &[1, 2]).await;
        read(&mut s, 1).await;
        send(&mut s, &[7; 16]).await;
        read(&mut s, 16).await;
        send(&mut s, &[0; 4]).await;
        begin(&mut s, 2, 2).await;
    })
    .await
    .unwrap();
    assert_eq!(with_password.exposure(), Exposure::PlainWithPassword);
    assert!(Exposure::PlainWithPassword.warning().is_some_and(|w| w.contains("password")));
    assert!(Exposure::Plain.warning().is_some());
    assert_eq!(Exposure::Encrypted.warning(), None);
}

#[tokio::test]
async fn encryption_is_verified_and_signs_in_by_name() {
    let o = |trust: bool| VncOptions {
        tls: Some(test_tls(trust)),
        require_encryption: true,
        username: Some("jo".into()),
        password: Some(Secret::new("pw")),
        ..options()
    };
    async fn script(mut s: DuplexStream) {
        send(&mut s, b"RFB 003.008\n").await;
        read(&mut s, 12).await;
        send(&mut s, &[3, 1, 2, 19]).await;
        assert_eq!(read(&mut s, 1).await, [19]);
        send(&mut s, &[0, 2]).await;
        assert_eq!(read(&mut s, 2).await, [0, 2]);
        send(&mut s, &Msg::default().u8(0).u8(3).u32(258).u32(260).u32(262).0).await;
        assert_eq!(read(&mut s, 4).await, [0, 0, 1, 6]);
        send(&mut s, &[1]).await;
        let Ok(mut s) = test_tls_acceptor().accept(s).await else { return };
        assert_eq!(read(&mut s, 12).await, [0, 0, 0, 2, 0, 0, 0, 2, b'j', b'o', b'p', b'w']);
        send(&mut s, &[0; 4]).await;
        begin(&mut s, 2, 2).await;
    }
    let (session, _) = against(o(true), script).await.unwrap();
    assert!(session.is_encrypted());
    assert_eq!(session.exposure(), Exposure::Encrypted);
    assert!(matches!(against(o(false), script).await, Err(Error::HostKey(_))));
    let open = against(o(true), async |mut s| {
        send(&mut s, b"RFB 003.008\n").await;
        read(&mut s, 12).await;
        send(&mut s, &[2, 1, 2]).await;
    });
    assert!(matches!(open.await, Err(Error::Unsupported(_))));
}

#[tokio::test]
async fn oversized_and_broken_pictures_end_the_session() {
    let big = against(options(), async |mut s| {
        no_password(&mut s).await;
        read(&mut s, 1).await;
        send(&mut s, &screen(0xFFFF, 0xFFFF)).await;
    });
    assert!(matches!(big.await, Err(Error::Protocol(_))));
    let long_name = against(options(), async |mut s| {
        no_password(&mut s).await;
        read(&mut s, 1).await;
        send(&mut s, &Msg::default().u16s(&[1, 1]).raw(&[0; 16]).u32(u32::MAX).0).await;
    });
    assert!(matches!(long_name.await, Err(Error::Protocol(_))));
    let mut bomb = Zipper::new();
    let bomb = bomb.pack(&vec![0; 1_000_000]);
    let cases = [
        Msg::updates(1).rect([1, 0, 2, 1], decode::RAW),
        Msg::updates(1).rect([0, 0, 1, 1], decode::COPY_RECT).u16s(&[2, 0]),
        Msg::updates(1).rect([0, 0, 0xFFFF, 0xFFFF], decode::DESKTOP_SIZE),
        Msg::updates(1).rect([0, 0, 600, 1], decode::CURSOR),
        Msg::updates(1).rect([0, 0, 2, 2], 7777),
        Msg::updates(1).rect([0, 0, 2, 2], decode::RRE).u32(5),
        Msg::updates(1).rect([0, 0, 2, 2], decode::ZRLE).u32(u32::MAX),
        Msg::updates(1).rect([0, 0, 2, 2], decode::ZLIB).raw(&bomb),
        Msg::updates(1).rect([0, 0, 2, 2], decode::ZRLE).u32(3).raw(&[1, 2, 3]),
        Msg::default().u8(3).raw(&[0; 3]).u32(u32::MAX),
        Msg::default().u8(99),
    ];
    for (i, message) in cases.into_iter().enumerate() {
        let (_session, mut events, mut server) = session(2, 2, options()).await;
        send(&mut server, &message.0).await;
        assert!(matches!(next(&mut events).await, VncEvent::Closed(Some(_))), "case {i}");
    }
    let (_session, mut events, server) = session(2, 2, options()).await;
    drop(server);
    let closed = VncEvent::Closed(Some("the server closed the connection".into()));
    assert_eq!(next(&mut events).await, closed);
}

#[test]
fn the_same_size_again_keeps_the_screen_memory_but_blanks_it() {
    let mut frame = blank(4, 2, 100).unwrap();
    frame.rgba.fill(7);
    let before = frame.rgba.as_ptr();
    resize(&mut frame, 4, 2, 100).unwrap();
    assert_eq!(frame.rgba.as_ptr(), before, "no new screen for the same size");
    assert!(frame.rgba.chunks(4).all(|p| p == BLACK));
    resize(&mut frame, 2, 2, 100).unwrap();
    assert_eq!((frame.width, frame.height, frame.rgba.len()), (2, 2, 16));
    assert!(resize(&mut frame, 20, 20, 100).is_err(), "still too large is refused");
}
