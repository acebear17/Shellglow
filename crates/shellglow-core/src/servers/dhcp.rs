// SPDX-License-Identifier: GPL-3.0-only
//! DHCP (RFC 2131): hands addresses to devices on one network. IPv4 only, and only from its own range.

use super::Ctx;
use crate::{Error, Result};
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

/// What to hand out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DhcpRange {
    /// This computer's address on that network.
    pub server: Ipv4Addr,
    pub first: Ipv4Addr,
    pub last: Ipv4Addr,
    pub mask: Ipv4Addr,
    /// The way to other networks, when there is one.
    pub router: Option<Ipv4Addr>,
    pub dns: Vec<Ipv4Addr>,
    pub lease_secs: u32,
}

/// A device that always gets the same address.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Reservation {
    /// Like `aa:bb:cc:dd:ee:ff`.
    pub mac: String,
    pub ip: Ipv4Addr,
}

impl Reservation {
    /// Check a hardware address and an address as typed.
    pub fn new(mac: &str, ip: &str) -> Result<Self> {
        let mac =
            parse_mac(mac).ok_or_else(|| Error::Invalid("that isn't a hardware (MAC) address".into()))?;
        let ip = ip.trim().parse().map_err(|_| Error::Invalid("that isn't an IPv4 address".into()))?;
        Ok(Self { mac: show_mac(&mac), ip })
    }
}

/// `AA-BB-CC-DD-EE-FF`, `aa:bb:...` or `aabb.ccdd.eeff`.
pub fn parse_mac(text: &str) -> Option<[u8; 6]> {
    let hex: String = text.chars().filter(|c| !matches!(c, ':' | '-' | '.' | ' ')).collect();
    if hex.len() != 12 {
        return None;
    }
    let mut out = [0u8; 6];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

fn show_mac(mac: &Mac) -> String {
    mac.map(|b| format!("{b:02x}")).join(":")
}

/// An address a device has, or was offered, and until when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaseInfo {
    pub mac: String,
    pub ip: Ipv4Addr,
    /// Seconds since 1970.
    pub until: i64,
    /// False while it is only offered.
    pub taken: bool,
}

/// What a running DHCP server shares with whoever started it.
#[derive(Clone, Default)]
pub struct Shared {
    pub reservations: Arc<Mutex<Vec<Reservation>>>,
    pub leases: Arc<Mutex<Vec<LeaseInfo>>>,
}

impl Shared {
    /// Hardware addresses are written as [`Reservation::new`] writes them, however they came (a saved list is read
    /// without it); one that isn't a hardware address can never match and is left out.
    pub fn set_reservations(&self, list: Vec<Reservation>) {
        let list = list
            .into_iter()
            .filter_map(|r| Some(Reservation { mac: show_mac(&parse_mac(&r.mac)?), ..r }))
            .collect();
        *self.reservations.lock().unwrap_or_else(PoisonError::into_inner) = list;
    }
    pub fn leases(&self) -> Vec<LeaseInfo> {
        self.leases.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// Whether `ip` is on the network `on` is on, with `mask`.
fn same_network(ip: Ipv4Addr, on: Ipv4Addr, mask: Ipv4Addr) -> bool {
    let mask = u32::from(mask);
    u32::from(ip) & mask == u32::from(on) & mask
}

/// Whether `ip` can be a device's address on its network: neither the network's own address nor the one
/// for everyone.
fn is_host(ip: Ipv4Addr, mask: Ipv4Addr) -> bool {
    let (ip, mask) = (u32::from(ip), u32::from(mask));
    ip & !mask != 0 && ip | mask != u32::MAX
}

impl DhcpRange {
    /// The address that reaches everyone on that network, and only there.
    pub(super) fn everyone(&self) -> Ipv4Addr {
        Ipv4Addr::from(u32::from(self.server) | !u32::from(self.mask))
    }
    fn holds(&self, ip: Ipv4Addr) -> bool {
        same_network(ip, self.server, self.mask)
    }
    /// Whether a question can be from a device on this network: one that has no address yet, or one of
    /// its addresses. Others are none of this server's business.
    pub(super) fn may_ask(&self, from: std::net::IpAddr) -> bool {
        match from.to_canonical() {
            std::net::IpAddr::V4(ip) => ip.is_unspecified() || self.holds(ip),
            std::net::IpAddr::V6(_) => false,
        }
    }
    /// Check that it makes sense before anything listens.
    pub fn check(&self) -> Result<()> {
        let (first, last, mask) = (u32::from(self.first), u32::from(self.last), u32::from(self.mask));
        let same = |a: Ipv4Addr| same_network(a, self.first, self.mask);
        let bad = |m: &str| Err(Error::Invalid(m.into()));
        if first > last {
            return bad("the first address comes after the last one");
        }
        if last - first >= 4096 {
            return bad("at most 4096 addresses can be handed out");
        }
        if mask.leading_ones() + mask.trailing_zeros() != 32 || mask.leading_ones() < 8 {
            return bad("the network mask isn't valid");
        }
        // The first and last address of a network belong to the network itself.
        if !is_host(self.first, self.mask) || !is_host(self.last, self.mask) {
            return bad("the range can't include the network's own address or the one for everyone");
        }
        if !same(self.last) || !same(self.server) {
            return bad("the addresses and this computer must be on the same network");
        }
        if self.router.is_some_and(|r| !same(r)) {
            return bad("the router must be on the same network");
        }
        if !(60..=2_592_000).contains(&self.lease_secs) {
            return bad("a lease lasts from 1 minute to 30 days");
        }
        Ok(())
    }
}

const DISCOVER: u8 = 1;
const OFFER: u8 = 2;
const REQUEST: u8 = 3;
const DECLINE: u8 = 4;
const ACK: u8 = 5;
const NAK: u8 = 6;
const RELEASE: u8 = 7;
const INFORM: u8 = 8;
const MAGIC: [u8; 4] = [99, 130, 83, 99];
/// How long an offer, or an address someone says is taken, is set aside.
const HOLD: Duration = Duration::from_secs(60);
const TAKEN: Duration = Duration::from_secs(600);

type Mac = [u8; 6];

struct Lease {
    ip: Ipv4Addr,
    until: Instant,
    taken: bool,
}

pub(super) struct Book {
    range: DhcpRange,
    leases: HashMap<Mac, Lease>,
    /// An address a device took and still has while it is offered another, and until when.
    held: HashMap<Mac, (Ipv4Addr, Instant)>,
    taken: HashMap<Ipv4Addr, Instant>,
    shared: Shared,
    /// The leases changed since they were last shown.
    changed: bool,
}

/// What one packet is answered from: the reservations as they are now, and who has which address.
struct View {
    /// Address → the devices it is kept for (as shown).
    kept: HashMap<Ipv4Addr, Vec<String>>,
    /// Device (as shown) → the address kept for it.
    keeps: HashMap<String, Ipv4Addr>,
    /// Address → the device whose lease runs.
    in_use: HashMap<Ipv4Addr, Mac>,
    /// The device asking (as shown), written out once rather than for every address looked at.
    me: String,
}

/// What to send back, and what to tell the person.
pub(super) struct Reply {
    pub packet: Vec<u8>,
    pub what: String,
    pub mac: String,
    /// Straight to an address the device already has; otherwise to everyone.
    pub to: Option<Ipv4Addr>,
}

impl Book {
    pub fn new(range: DhcpRange, shared: Shared) -> Self {
        Self {
            range,
            leases: HashMap::new(),
            held: HashMap::new(),
            taken: HashMap::new(),
            shared,
            changed: false,
        }
    }

    /// The reservations, read once, and the running leases by address.
    fn view(&self, now: Instant, mac: &Mac) -> View {
        let list = self.shared.reservations.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let (mut kept, mut keeps) = (HashMap::new(), HashMap::new());
        for x in list {
            // The first reservation for a device counts, as it always has.
            keeps.entry(x.mac.clone()).or_insert(x.ip);
            kept.entry(x.ip).or_insert_with(Vec::new).push(x.mac);
        }
        let leased = self.leases.iter().filter(|(_, l)| l.until > now).map(|(m, l)| (l.ip, *m));
        let held = self.held.iter().filter(|(_, (_, until))| *until > now).map(|(m, (ip, _))| (*ip, *m));
        let in_use = leased.chain(held).collect();
        View { kept, keeps, in_use, me: show_mac(mac) }
    }
    /// The address kept for a device, when it is one this network can use.
    fn reserved_for(&self, view: &View) -> Option<Ipv4Addr> {
        let usable = |ip: &Ipv4Addr| self.range.holds(*ip) && is_host(*ip, self.range.mask);
        view.keeps.get(&view.me).copied().filter(usable)
    }
    fn inside(&self, ip: Ipv4Addr) -> bool {
        (self.range.first..=self.range.last).contains(&ip)
    }
    fn free(&self, view: &View, ip: Ipv4Addr, mac: &Mac, now: Instant) -> bool {
        let me = &view.me;
        let mine = view.keeps.get(me).is_some_and(|kept| *kept == ip);
        // Kept for another device: never given to this one.
        let theirs = view.kept.get(&ip).is_some_and(|owners| owners.iter().any(|o| o != me));
        (self.inside(ip) || mine)
            && !theirs
            && ip != self.range.server
            && Some(ip) != self.range.router
            && self.taken.get(&ip).is_none_or(|t| *t <= now)
            && view.in_use.get(&ip).is_none_or(|holder| holder == mac)
    }
    /// The address kept for it, the same one as before, the one asked for, or the first free one.
    fn choose(&self, view: &View, mac: &Mac, wish: Option<Ipv4Addr>, now: Instant) -> Option<Ipv4Addr> {
        // A device with a reservation gets that address or none.
        if let Some(kept) = self.reserved_for(view) {
            return self.free(view, kept, mac, now).then_some(kept);
        }
        let before = self.held.get(mac).map(|h| h.0).or_else(|| self.leases.get(mac).map(|l| l.ip));
        let all = u32::from(self.range.first)..=u32::from(self.range.last);
        let mut order = before.into_iter().chain(wish).chain(all.map(Ipv4Addr::from));
        order.find(|ip| self.free(view, *ip, mac, now))
    }
    /// Let whoever started the server see the leases.
    fn publish(&self, now: Instant) {
        let wall = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        let row = |mac: &Mac, ip: Ipv4Addr, until: Instant, taken: bool| LeaseInfo {
            mac: show_mac(mac),
            ip,
            until: wall + i64::try_from(until.saturating_duration_since(now).as_secs()).unwrap_or(0),
            taken,
        };
        // An address a device still has while it is offered another is its own row.
        let held = self.held.iter().filter(|(_, h)| h.1 > now).map(|(mac, h)| row(mac, h.0, h.1, true));
        let mut list: Vec<LeaseInfo> =
            self.leases.iter().map(|(mac, l)| row(mac, l.ip, l.until, l.taken)).chain(held).collect();
        list.sort_by_key(|l| u32::from(l.ip));
        *self.shared.leases.lock().unwrap_or_else(PoisonError::into_inner) = list;
    }

    /// Answer one packet, or say nothing.
    pub fn answer(&mut self, packet: &[u8], now: Instant) -> Option<Reply> {
        let r = self.answer_inner(packet, now);
        if std::mem::take(&mut self.changed) {
            self.publish(now);
        }
        r
    }
    fn answer_inner(&mut self, packet: &[u8], now: Instant) -> Option<Reply> {
        let ask = Ask::parse(packet)?;
        // What has ended is forgotten, so made-up devices can't fill the memory.
        let before = (self.leases.len(), self.held.len());
        self.leases.retain(|_, l| l.until > now);
        self.held.retain(|_, (_, until)| *until > now);
        self.taken.retain(|_, t| *t > now);
        self.changed |= (self.leases.len(), self.held.len()) != before;
        let mac = ask.mac;
        let here = self.range.server;
        let view = self.view(now, &mac);
        match ask.kind {
            DISCOVER => {
                let ip = self.choose(&view, &mac, ask.wish, now)?;
                // An offer never shortens a lease that runs: anyone can send in someone else's name.
                let until = self
                    .leases
                    .get(&mac)
                    .filter(|l| l.ip == ip)
                    .map_or(now + HOLD, |l| l.until.max(now + HOLD));
                let taken = self.leases.get(&mac).is_some_and(|l| l.ip == ip && l.taken);
                // The offer may never arrive: until another is taken, the device still has this one.
                if let Some(old) = self.leases.get(&mac).filter(|l| l.taken && l.ip != ip) {
                    self.held.insert(mac, (old.ip, old.until));
                }
                self.leases.insert(mac, Lease { ip, until, taken });
                self.changed = true;
                Some(self.reply(&ask, OFFER, Some(ip)))
            }
            REQUEST => {
                if ask.server.is_some_and(|s| s != here) {
                    // It chose another server's offer.
                    return None;
                }
                let ip = ask.wish.or(ask.current)?;
                let known = self.leases.get(&mac).is_some_and(|l| l.ip == ip);
                if (known || ask.server.is_some()) && self.free(&view, ip, &mac, now) {
                    let until = now + Duration::from_secs(u64::from(self.range.lease_secs));
                    self.leases.insert(mac, Lease { ip, until, taken: true });
                    self.held.remove(&mac);
                    self.changed = true;
                    return Some(self.reply(&ask, ACK, Some(ip)));
                }
                // Asking us, or for an address of another network: no. Otherwise it isn't our business.
                let elsewhere = !self.range.holds(ip);
                (ask.server.is_some() || elsewhere).then(|| self.reply(&ask, NAK, None))
            }
            DECLINE => {
                // Only about an address this device was given and took: one that was only offered
                // can't be set aside, or anyone could set the whole range aside, one made-up device at a time.
                let ip = ask.wish?;
                if self.held.get(&mac).is_some_and(|h| h.0 == ip) {
                    self.taken.insert(ip, now + TAKEN);
                    self.held.remove(&mac);
                    self.changed = true;
                } else if self.leases.get(&mac).is_some_and(|l| l.ip == ip && l.taken) {
                    self.taken.insert(ip, now + TAKEN);
                    self.leases.remove(&mac);
                    self.changed = true;
                }
                None
            }
            RELEASE => {
                let ip = ask.current?;
                if self.held.get(&mac).is_some_and(|h| h.0 == ip) {
                    self.held.remove(&mac);
                    self.changed = true;
                }
                if self.leases.get(&mac).is_some_and(|l| l.ip == ip) {
                    self.leases.remove(&mac);
                    self.changed = true;
                }
                None
            }
            INFORM => Some(self.reply(&ask, ACK, None)),
            _ => None,
        }
    }

    fn reply(&self, ask: &Ask, kind: u8, ip: Option<Ipv4Addr>) -> Reply {
        let r = &self.range;
        let mut p = vec![0u8; 236];
        let mut put = |at: usize, b: &[u8]| {
            if let Some(x) = p.get_mut(at..at + b.len()) {
                x.copy_from_slice(b);
            }
        };
        put(0, &[2, 1, 6, 0]);
        put(4, &ask.xid);
        put(10, &ask.flags);
        if kind != NAK {
            put(12, &ask.current.unwrap_or(Ipv4Addr::UNSPECIFIED).octets());
        }
        put(16, &ip.unwrap_or(Ipv4Addr::UNSPECIFIED).octets());
        put(20, &r.server.octets());
        put(28, &ask.mac);
        p.extend(MAGIC);
        let mut option = |code: u8, b: &[u8]| {
            p.push(code);
            p.push(u8::try_from(b.len()).unwrap_or(0));
            p.extend(b);
        };
        option(53, &[kind]);
        option(54, &r.server.octets());
        if kind != NAK {
            if ip.is_some() {
                option(51, &r.lease_secs.to_be_bytes());
            }
            option(1, &r.mask.octets());
            if let Some(x) = r.router {
                option(3, &x.octets());
            }
            let dns: Vec<u8> = r.dns.iter().take(4).flat_map(|d| d.octets()).collect();
            if !dns.is_empty() {
                option(6, &dns);
            }
        }
        p.push(255);
        p.resize(p.len().max(300), 0);
        let what = match (kind, ip) {
            (OFFER, Some(ip)) => format!("offered {ip}"),
            (ACK, Some(ip)) => format!("got {ip}"),
            (NAK, _) => "was told to ask again".into(),
            _ => "got the network's settings".into(),
        };
        // Straight to a device only on this network, or others could be made to receive our answers.
        let to = ask.current.filter(|a| kind == ACK && r.holds(*a));
        let mac = ask.mac.map(|b| format!("{b:02x}")).join(":");
        Reply { packet: p, what, mac, to }
    }
}

struct Ask {
    kind: u8,
    xid: [u8; 4],
    flags: [u8; 2],
    /// The address it has already.
    current: Option<Ipv4Addr>,
    mac: Mac,
    wish: Option<Ipv4Addr>,
    server: Option<Ipv4Addr>,
}

impl Ask {
    fn parse(p: &[u8]) -> Option<Self> {
        // A question, from Ethernet, not passed on by a relay.
        if p.get(..3)? != [1, 1, 6] || p.get(236..240)? != MAGIC || p.get(24..28)? != [0; 4] {
            return None;
        }
        let ip = |b: &[u8]| <[u8; 4]>::try_from(b).ok().map(Ipv4Addr::from);
        let mut ask = Self {
            kind: 0,
            xid: p.get(4..8)?.try_into().ok()?,
            flags: p.get(10..12)?.try_into().ok()?,
            current: ip(p.get(12..16)?).filter(|a| !a.is_unspecified()),
            mac: p.get(28..34)?.try_into().ok()?,
            wish: None,
            server: None,
        };
        let mut rest = p.get(240..)?;
        while let [code, more @ ..] = rest {
            match code {
                0 => rest = more,
                255 => break,
                _ => {
                    let (len, data) = more.split_first()?;
                    let value = data.get(..usize::from(*len))?;
                    match code {
                        50 => ask.wish = ip(value),
                        53 => ask.kind = *value.first()?,
                        54 => ask.server = ip(value),
                        _ => {}
                    }
                    rest = data.get(usize::from(*len)..)?;
                }
            }
        }
        (ask.kind != 0).then_some(ask)
    }
}

/// The network card that reaches `range`'s network, from Linux's routing table (`/proc/net/route`), so
/// the server can listen on that card alone.
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only Linux names its cards this way"))]
pub(super) fn card_for(routes: &str, range: &DhcpRange) -> Option<String> {
    // The table writes addresses as numbers in this computer's own byte order.
    let read = |hex: &str| u32::from_str_radix(hex, 16).ok().map(|v| Ipv4Addr::from(v.to_ne_bytes()));
    routes.lines().skip(1).find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [name, destination, _, _, _, _, _, mask, ..] = fields.as_slice() else { return None };
        let network = read(destination)?;
        (read(mask)? == range.mask
            && same_network(network, range.server, range.mask)
            && is_network(network, range.mask))
        .then(|| (*name).to_string())
    })
}

/// Whether `ip` is the network's own address (all host bits zero).
fn is_network(ip: Ipv4Addr, mask: Ipv4Addr) -> bool {
    u32::from(ip) & !u32::from(mask) == 0
}

/// Questions one address may ask each second, and at once.
const PER_SECOND: u64 = 20;
const AT_ONCE: u64 = 40;

pub(super) async fn serve(socket: UdpSocket, range: DhcpRange, shared: Shared, ctx: Ctx) {
    let everyone = range.everyone();
    let mut book = Book::new(range, shared);
    let mut buffer = vec![0u8; 2048];
    // Each question may cost a scan of the whole range, and anyone can ask in any device's name. Devices
    // without an address yet all ask from 0.0.0.0, so they share one allowance.
    let rate = super::Rate::new(PER_SECOND, AT_ONCE);
    loop {
        // An unreachable device shows up as an error; the others go on.
        let Ok((n, from)) = socket.recv_from(&mut buffer).await else { continue };
        // Listening everywhere hears other networks too; they are none of our business.
        if !book.range.may_ask(from.ip()) || !rate.allow(from.ip(), Instant::now()) {
            continue;
        }
        let Some(r) = buffer.get(..n).and_then(|p| book.answer(p, Instant::now())) else { continue };
        let direct = r.to.filter(|a| from.ip() == *a);
        let to = SocketAddr::from((direct.unwrap_or(everyone), 68));
        match socket.send_to(&r.packet, to).await {
            Ok(_) => ctx.client(r.mac, r.what),
            Err(e) => ctx.warn(format!("{}: could not be answered: {e}", r.mac)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reserved_device_always_gets_its_address_and_nobody_else_does() {
        let shared = Shared::default();
        shared.set_reservations(vec![Reservation::new("00-00-00-00-00-01", "10.0.0.200").unwrap()]);
        let mut book = Book::new(range(), shared.clone());
        let now = Instant::now();
        let offer = book.answer(&ask(1, DISCOVER, &[]), now).unwrap();
        assert_eq!(offer.what, "offered 10.0.0.200");
        // Another device asking for it gets something else.
        let other = book.answer(&ask(9, DISCOVER, &[(50, [10, 0, 0, 200])]), now).unwrap();
        assert_ne!(other.what, "offered 10.0.0.200");
        assert_eq!(shared.leases().len(), 2);
        assert!(
            Reservation::new("zz", "10.0.0.1").is_err() && Reservation::new("aabbccddeeff", "x").is_err()
        );
    }

    #[test]
    fn a_reservation_matches_however_its_hardware_address_was_written() {
        // As a saved list is read back: without Reservation::new.
        let shared = Shared::default();
        let ip = Ipv4Addr::new(10, 0, 0, 3);
        let typed = |mac: &str| Reservation { mac: mac.into(), ip };
        shared.set_reservations(vec![typed("00-00-00-00-00-0A"), typed("not a mac")]);
        assert_eq!(*shared.reservations.lock().unwrap(), [typed("00:00:00:00:00:0a")]);
        let mut book = Book::new(range(), shared);
        let offer = book.answer(&ask(10, DISCOVER, &[]), Instant::now()).unwrap();
        assert_eq!(offer.what, "offered 10.0.0.3");
    }

    #[test]
    fn an_address_a_device_still_has_is_kept_while_another_is_offered() {
        let shared = Shared::default();
        let mut book = Book::new(range(), shared.clone());
        let now = Instant::now();
        let take = |ip| [(54, [10, 0, 0, 1]), (50, [10, 0, 0, ip])];
        book.answer(&ask(1, DISCOVER, &[]), now).unwrap();
        book.answer(&ask(1, REQUEST, &take(2)), now).unwrap();
        // A new reservation: the device is offered it, and may never see the offer.
        shared.set_reservations(vec![Reservation::new("00:00:00:00:00:01", "10.0.0.3").unwrap()]);
        assert_eq!(given(&book.answer(&ask(1, DISCOVER, &[]), now).unwrap()), Ipv4Addr::new(10, 0, 0, 3));
        let later = now + Duration::from_secs(120);
        assert!(book.answer(&ask(2, DISCOVER, &[]), now).is_none(), "it still has 10.0.0.2");
        assert!(book.answer(&ask(2, DISCOVER, &[]), later).is_none(), "even once the offer ran out");
        // Once it takes the new one, the old one is free.
        book.answer(&ask(1, DISCOVER, &[]), later).unwrap();
        assert_eq!(kind(&book.answer(&ask(1, REQUEST, &take(3)), later).unwrap()), ACK);
        assert_eq!(given(&book.answer(&ask(2, DISCOVER, &[]), later).unwrap()), Ipv4Addr::new(10, 0, 0, 2));
    }

    #[test]
    fn an_address_a_device_still_has_is_free_once_released() {
        let shared = Shared::default();
        let mut book = Book::new(range(), shared.clone());
        let now = Instant::now();
        book.answer(&ask(1, DISCOVER, &[]), now).unwrap();
        book.answer(&ask(1, REQUEST, &[(54, [10, 0, 0, 1]), (50, [10, 0, 0, 2])]), now).unwrap();
        shared.set_reservations(vec![Reservation::new("00:00:00:00:00:01", "10.0.0.3").unwrap()]);
        book.answer(&ask(1, DISCOVER, &[]), now).unwrap();
        let mut release = ask(1, RELEASE, &[]);
        release[12..16].copy_from_slice(&[10, 0, 0, 2]);
        assert!(book.answer(&release, now).is_none());
        assert_eq!(given(&book.answer(&ask(2, DISCOVER, &[]), now).unwrap()), Ipv4Addr::new(10, 0, 0, 2));
    }

    #[test]
    fn a_held_address_that_ran_out_leaves_the_list() {
        let shared = Shared::default();
        let mut book = Book::new(range(), shared.clone());
        let start = Instant::now();
        book.answer(&ask(1, DISCOVER, &[]), start).unwrap();
        book.answer(&ask(1, REQUEST, &[(54, [10, 0, 0, 1]), (50, [10, 0, 0, 2])]), start).unwrap();
        shared.set_reservations(vec![Reservation::new("00:00:00:00:00:01", "10.0.0.3").unwrap()]);
        book.answer(&ask(1, DISCOVER, &[]), start).unwrap();
        let listed = || shared.leases.lock().unwrap().iter().map(|l| l.ip.octets()[3]).collect::<Vec<_>>();
        // The offer lapses, then the lease on the address it had.
        let _ = book.answer(&ask(2, INFORM, &[]), start + Duration::from_secs(120));
        assert_eq!(listed(), [2]);
        let _ = book.answer(&ask(2, INFORM, &[]), start + Duration::from_secs(2 * 24 * 3600));
        assert!(listed().is_empty());
    }

    #[test]
    fn an_address_a_device_still_has_can_be_declined() {
        let shared = Shared::default();
        let mut book = Book::new(range(), shared.clone());
        let now = Instant::now();
        book.answer(&ask(1, DISCOVER, &[]), now).unwrap();
        book.answer(&ask(1, REQUEST, &[(54, [10, 0, 0, 1]), (50, [10, 0, 0, 2])]), now).unwrap();
        shared.set_reservations(vec![Reservation::new("00:00:00:00:00:01", "10.0.0.3").unwrap()]);
        book.answer(&ask(1, DISCOVER, &[]), now).unwrap();
        // Both are listed: the one it has, and the one offered.
        let listed: Vec<_> =
            shared.leases.lock().unwrap().iter().map(|l| (l.ip.octets()[3], l.taken)).collect();
        assert_eq!(listed, [(2, true), (3, false)]);
        // It finds someone else on the address it has: set aside, and not offered to it again.
        assert!(book.answer(&ask(1, DECLINE, &[(50, [10, 0, 0, 2])]), now).is_none());
        shared.set_reservations(Vec::new());
        assert_eq!(given(&book.answer(&ask(1, DISCOVER, &[]), now).unwrap()), Ipv4Addr::new(10, 0, 0, 3));
    }

    fn range() -> DhcpRange {
        DhcpRange {
            server: Ipv4Addr::new(10, 0, 0, 1),
            first: Ipv4Addr::new(10, 0, 0, 1),
            last: Ipv4Addr::new(10, 0, 0, 3),
            mask: Ipv4Addr::new(255, 255, 255, 0),
            router: Some(Ipv4Addr::new(10, 0, 0, 1)),
            dns: vec![Ipv4Addr::new(1, 1, 1, 1)],
            lease_secs: 3600,
        }
    }
    fn ask(mac: u8, kind: u8, options: &[(u8, [u8; 4])]) -> Vec<u8> {
        let mut p = vec![0u8; 236];
        p[..3].copy_from_slice(&[1, 1, 6]);
        p[4..8].copy_from_slice(&[9, 8, 7, 6]);
        p[33] = mac;
        p.extend(MAGIC);
        p.extend([53, 1, kind]);
        for (c, v) in options {
            p.extend([*c, 4]);
            p.extend(v);
        }
        p.push(255);
        p
    }
    fn given(r: &Reply) -> Ipv4Addr {
        Ipv4Addr::from(<[u8; 4]>::try_from(&r.packet[16..20]).unwrap())
    }
    fn kind(r: &Reply) -> u8 {
        r.packet[242]
    }

    #[test]
    fn a_device_is_offered_an_address_and_keeps_it() {
        let (mut b, now) = (Book::new(range(), Shared::default()), Instant::now());
        let o = b.answer(&ask(1, DISCOVER, &[]), now).unwrap();
        // Never this computer's own address.
        assert_eq!((kind(&o), given(&o)), (OFFER, Ipv4Addr::new(10, 0, 0, 2)));
        assert_eq!(&o.packet[4..8], &[9, 8, 7, 6]);
        let a = b.answer(&ask(1, REQUEST, &[(54, [10, 0, 0, 1]), (50, [10, 0, 0, 2])]), now).unwrap();
        assert_eq!((kind(&a), given(&a)), (ACK, Ipv4Addr::new(10, 0, 0, 2)));
        assert!(a.packet.windows(6).any(|w| w == [6, 4, 1, 1, 1, 1]), "the DNS server is told");
        // The next one gets another, and the same one its own again.
        assert_eq!(given(&b.answer(&ask(2, DISCOVER, &[]), now).unwrap()), Ipv4Addr::new(10, 0, 0, 3));
        assert_eq!(given(&b.answer(&ask(1, DISCOVER, &[]), now).unwrap()), Ipv4Addr::new(10, 0, 0, 2));
        // Nothing left; then a released one is free again.
        assert!(b.answer(&ask(3, DISCOVER, &[]), now).is_none());
        // Someone else can't give it away, and nor can a packet that names no address.
        assert!(b.answer(&ask(2, RELEASE, &[]), now).is_none());
        assert!(b.answer(&ask(3, DISCOVER, &[]), now).is_none());
        let mut mine = ask(2, RELEASE, &[]);
        mine[12..16].copy_from_slice(&[10, 0, 0, 3]);
        assert!(b.answer(&mine, now).is_none());
        assert_eq!(given(&b.answer(&ask(3, DISCOVER, &[]), now).unwrap()), Ipv4Addr::new(10, 0, 0, 3));
        // Leases end.
        let later = now + Duration::from_secs(4000);
        assert!(b.answer(&ask(4, DISCOVER, &[]), later).is_some());
    }
    #[test]
    fn wrong_requests_are_refused_or_left_alone() {
        let (mut b, now) = (Book::new(range(), Shared::default()), Instant::now());
        assert_eq!(kind(&b.answer(&ask(1, REQUEST, &[(50, [192, 168, 1, 9])]), now).unwrap()), NAK);
        assert!(b.answer(&ask(1, REQUEST, &[(54, [10, 0, 0, 9]), (50, [10, 0, 0, 2])]), now).is_none());
        assert!(b.answer(&ask(1, REQUEST, &[(50, [10, 0, 0, 2])]), now).is_none());
        // The device took it, then finds someone else using it: the next address is offered.
        assert_eq!(given(&b.answer(&ask(1, DISCOVER, &[]), now).unwrap()), Ipv4Addr::new(10, 0, 0, 2));
        let took = b.answer(&ask(1, REQUEST, &[(54, [10, 0, 0, 1]), (50, [10, 0, 0, 2])]), now).unwrap();
        assert_eq!(kind(&took), ACK);
        assert!(b.answer(&ask(2, DECLINE, &[(50, [10, 0, 0, 2])]), now).is_none());
        assert!(b.answer(&ask(1, DECLINE, &[(50, [10, 0, 0, 2])]), now).is_none());
        assert_eq!(given(&b.answer(&ask(1, DISCOVER, &[]), now).unwrap()), Ipv4Addr::new(10, 0, 0, 3));
        // Rubbish.
        for n in 0..260 {
            let p = ask(1, DISCOVER, &[(50, [1, 2, 3, 4])]);
            let _ = b.answer(p.get(..n).unwrap_or(&p), now);
        }
    }
    #[test]
    fn an_ended_lease_is_not_given_back_while_another_has_the_address() {
        let (mut b, now) = (Book::new(range(), Shared::default()), Instant::now());
        let mine = [(54, [10, 0, 0, 1]), (50, [10, 0, 0, 2])];
        b.answer(&ask(1, DISCOVER, &[]), now).unwrap();
        b.answer(&ask(1, REQUEST, &mine), now).unwrap();
        // A packet in its name doesn't shorten the lease.
        b.answer(&ask(1, DISCOVER, &[]), now).unwrap();
        let soon = now + Duration::from_secs(120);
        assert_eq!(given(&b.answer(&ask(2, DISCOVER, &[]), soon).unwrap()), Ipv4Addr::new(10, 0, 0, 3));
        let later = now + Duration::from_secs(4000);
        assert_eq!(
            given(&b.answer(&ask(2, DISCOVER, &[(50, [10, 0, 0, 2])]), later).unwrap()),
            Ipv4Addr::new(10, 0, 0, 2)
        );
        assert_eq!(kind(&b.answer(&ask(1, REQUEST, &mine), later).unwrap()), NAK);
        // Made-up devices leave nothing behind.
        for m in 0..200 {
            b.answer(&ask(m, DISCOVER, &[]), later);
        }
        b.answer(&ask(1, DISCOVER, &[]), later + Duration::from_secs(9000));
        assert!(b.leases.len() <= 2);
    }
    #[test]
    fn only_a_taken_address_can_be_declined() {
        let (mut b, now) = (Book::new(range(), Shared::default()), Instant::now());
        // Offered only: saying it is taken sets nothing aside, so made-up devices can't use up the range.
        assert_eq!(given(&b.answer(&ask(1, DISCOVER, &[]), now).unwrap()), Ipv4Addr::new(10, 0, 0, 2));
        assert!(b.answer(&ask(1, DECLINE, &[(50, [10, 0, 0, 2])]), now).is_none());
        assert!(b.taken.is_empty());
        assert_eq!(given(&b.answer(&ask(1, DISCOVER, &[]), now).unwrap()), Ipv4Addr::new(10, 0, 0, 2));
    }

    #[test]
    fn leases_are_shown_only_when_they_change() {
        let shared = Shared::default();
        let (mut b, now) = (Book::new(range(), shared.clone()), Instant::now());
        b.answer(&ask(1, DISCOVER, &[]), now).unwrap();
        assert_eq!(shared.leases().len(), 1);
        // Whoever started it may change what it shows; a packet that changes nothing doesn't put it back.
        shared.leases.lock().unwrap().clear();
        assert!(b.answer(&ask(1, RELEASE, &[]), now).is_none());
        assert!(shared.leases().is_empty());
        b.answer(&ask(2, DISCOVER, &[]), now).unwrap();
        assert_eq!(shared.leases().len(), 2);
    }

    #[test]
    fn only_its_own_network_is_answered() {
        let r = range();
        for ok in ["0.0.0.0", "10.0.0.7", "::ffff:10.0.0.9"] {
            assert!(r.may_ask(ok.parse().unwrap()), "{ok}");
        }
        for not in ["192.168.1.7", "10.0.1.7", "fe80::1"] {
            assert!(!r.may_ask(not.parse().unwrap()), "{not}");
        }
    }

    #[test]
    fn the_card_on_its_network_is_found() {
        let hex = |ip: [u8; 4]| format!("{:08X}", u32::from_ne_bytes(ip));
        let table = format!(
            "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
             wlan0\t{}\t{}\t0003\t0\t0\t600\t{}\t0\t0\t0\n\
             eth1\t{}\t00000000\t0001\t0\t0\t100\t{}\t0\t0\t0\n\
             eth0\t{}\t00000000\t0001\t0\t0\t100\t{}\t0\t0\t0\n",
            hex([0, 0, 0, 0]),
            hex([192, 168, 1, 1]),
            hex([0, 0, 0, 0]),
            hex([10, 0, 0, 0]),
            hex([255, 255, 0, 0]),
            hex([10, 0, 0, 0]),
            hex([255, 255, 255, 0]),
        );
        assert_eq!(card_for(&table, &range()).as_deref(), Some("eth0"));
        let other = DhcpRange { server: Ipv4Addr::new(172, 16, 0, 1), ..range() };
        assert_eq!(card_for(&table, &other), None);
        assert_eq!(card_for("", &range()), None);
    }

    #[test]
    fn ranges_must_make_sense() {
        assert!(range().check().is_ok());
        assert!(DhcpRange { first: Ipv4Addr::new(10, 0, 0, 9), ..range() }.check().is_err());
        assert!(DhcpRange { first: Ipv4Addr::new(10, 0, 0, 0), ..range() }.check().is_err());
        assert!(DhcpRange { last: Ipv4Addr::new(10, 0, 0, 255), ..range() }.check().is_err());
        assert!(DhcpRange { last: Ipv4Addr::new(10, 0, 1, 9), ..range() }.check().is_err());
        assert!(DhcpRange { mask: Ipv4Addr::new(255, 0, 255, 0), ..range() }.check().is_err());
        assert!(DhcpRange { server: Ipv4Addr::new(10, 1, 0, 1), ..range() }.check().is_err());
        assert!(DhcpRange { lease_secs: 5, ..range() }.check().is_err());
    }
}
