// SPDX-License-Identifier: GPL-3.0-only
//! Serial ports.

use super::{FromRemote, Link, ToRemote, link};
use crate::model::Serial;
use crate::{Error, Result};
use std::io::{Read, Write};
use std::time::Duration;

/// Usual speeds, for pickers. Any other number may be typed.
pub const SPEEDS: [u32; 11] =
    [1200, 2400, 4800, 9600, 19200, 38400, 57600, 115_200, 230_400, 460_800, 921_600];

/// A port this computer has, and what is plugged into it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub name: String,
    pub device: String,
}
impl Port {
    /// "COM3 (USB Serial Device)".
    pub fn label(&self) -> String {
        // Windows already ends the device's name with the port's.
        let device = self.device.replace(&format!("({})", self.name), "");
        let device = device.trim();
        if device.is_empty() { self.name.clone() } else { format!("{} ({device})", self.name) }
    }
}

/// The ports this computer has now.
pub fn ports() -> Vec<Port> {
    let mut v: Vec<Port> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|p| Port {
            name: p.port_name,
            device: match p.port_type {
                serialport::SerialPortType::UsbPort(u) => u.product.or(u.manufacturer).unwrap_or_default(),
                _ => String::new(),
            },
        })
        .collect();
    v.sort_by_key(|p| (p.name.len(), p.name.clone()));
    v.dedup();
    v
}

/// Check settings before opening a port.
pub fn settings(
    s: &Serial,
) -> Result<(u32, serialport::DataBits, serialport::Parity, serialport::StopBits, serialport::FlowControl)> {
    use serialport::{DataBits, FlowControl, Parity, StopBits};
    let bad = |m: &str| Error::Invalid(m.into());
    let baud = if s.baud == 0 { 9600 } else { s.baud };
    let data = match s.data_bits {
        0 | 8 => DataBits::Eight,
        7 => DataBits::Seven,
        6 => DataBits::Six,
        5 => DataBits::Five,
        _ => return Err(bad("data bits must be 5 to 8")),
    };
    let parity = match s.parity.as_str() {
        "" | "none" => Parity::None,
        "odd" => Parity::Odd,
        "even" => Parity::Even,
        _ => return Err(bad("parity must be none, odd or even")),
    };
    let stop = match s.stop_bits {
        0 | 1 => StopBits::One,
        2 => StopBits::Two,
        _ => return Err(bad("stop bits must be 1 or 2")),
    };
    let flow = match s.flow.as_str() {
        "" | "none" => FlowControl::None,
        "software" => FlowControl::Software,
        "hardware" => FlowControl::Hardware,
        _ => return Err(bad("flow control must be none, software or hardware")),
    };
    Ok((baud, data, parity, stop, flow))
}

pub fn open(s: &Serial) -> Result<Link> {
    let (baud, data, parity, stop, flow) = settings(s)?;
    if s.port.is_empty() {
        return Err(Error::Invalid("choose a serial port".into()));
    }
    let port = serialport::new(&s.port, baud)
        .data_bits(data)
        .parity(parity)
        .stop_bits(stop)
        .flow_control(flow)
        .timeout(Duration::from_millis(50))
        .open()
        .map_err(|e| Error::Connect(format!("{}: {e}", s.port)))?;
    let mut reader = port.try_clone().map_err(|e| Error::Connect(e.to_string()))?;
    let mut writer = port;
    let (l, mut end) = link();
    let tx = end.tx.clone();
    std::thread::spawn(move || pump(&mut reader, &tx));
    std::thread::spawn(move || feed(&mut writer, &mut end.rx, &end.tx));
    Ok(l)
}

/// Tries in a row in which a port takes nothing (each waits for the port's timeout) before it is given up:
/// about ten seconds of a device holding back with flow control.
const STALLED_WRITES: u32 = 200;

/// Pass what is typed on to the port until the terminal closes or the port stops taking it.
fn feed(
    writer: &mut impl Write,
    rx: &mut tokio::sync::mpsc::Receiver<ToRemote>,
    tx: &tokio::sync::mpsc::Sender<FromRemote>,
) {
    while let Some(m) = rx.blocking_recv() {
        match m {
            ToRemote::Data(b) => {
                if let Err(e) = write_patiently(writer, &b) {
                    let reason = match e.kind() {
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WriteZero => {
                            "the port doesn't take what is typed (is the device holding it back?)".to_string()
                        }
                        _ => e.to_string(),
                    };
                    let _ = tx.blocking_send(FromRemote::Closed { code: None, reason });
                    return;
                }
            }
            ToRemote::Close => {
                let _ = tx.blocking_send(FromRemote::Closed { code: None, reason: "closed".into() });
                return;
            }
            ToRemote::Resize { .. } => {}
        }
    }
}

/// Write all of `data`, waiting out a port that is busy for a while.
fn write_patiently(writer: &mut impl Write, mut data: &[u8]) -> std::io::Result<()> {
    use std::io::ErrorKind;
    let mut stalled = 0;
    while !data.is_empty() {
        let kind = match writer.write(data) {
            Ok(n @ 1..) => {
                data = data.get(n..).unwrap_or_default();
                stalled = 0;
                continue;
            }
            Ok(0) => ErrorKind::WriteZero,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WriteZero) => e.kind(),
            Err(e) => return Err(e),
        };
        stalled += 1;
        if stalled >= STALLED_WRITES {
            return Err(kind.into());
        }
        // A port that says "nothing" at once would spin otherwise; one that timed out has waited already.
        if kind == ErrorKind::WriteZero {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    writer.flush()
}

/// Empty reads in a row that mean the port has gone (an unplugged adapter on Linux reads nothing at
/// once, every time).
const EMPTY_READS: u32 = 3;

/// Pass what the port says on until it closes, goes away or nobody listens any more.
fn pump(reader: &mut impl Read, tx: &tokio::sync::mpsc::Sender<FromRemote>) {
    let mut buf = [0u8; 4096];
    let mut empty = 0;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => {
                empty += 1;
                if empty >= EMPTY_READS {
                    let reason = "the port went away (was it unplugged?)".to_string();
                    let _ = tx.blocking_send(FromRemote::Closed { code: None, reason });
                    return;
                }
                if tx.is_closed() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(n) => {
                empty = 0;
                if tx.blocking_send(FromRemote::Data(buf.get(..n).unwrap_or_default().to_vec())).is_err() {
                    return;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                empty = 0;
                if tx.is_closed() {
                    return;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => {
                let _ = tx.blocking_send(FromRemote::Closed { code: None, reason: e.to_string() });
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ports_read_like_a_list() {
        let p = |n: &str, d: &str| Port { name: n.into(), device: d.into() }.label();
        assert_eq!(p("COM3", "USB Serial Device (COM3)"), "COM3 (USB Serial Device)");
        assert_eq!(p("COM1", ""), "COM1");
        assert!(SPEEDS.contains(&9600) && SPEEDS.is_sorted());
    }
    #[test]
    fn settings_have_defaults_and_limits() {
        let s = settings(&Serial::default()).unwrap();
        assert_eq!((s.0, s.1), (9600, serialport::DataBits::Eight));
        assert!(settings(&Serial { data_bits: 9, ..Default::default() }).is_err());
        assert!(settings(&Serial { parity: "maybe".into(), ..Default::default() }).is_err());
        assert!(settings(&Serial { flow: "hardware".into(), baud: 250_000, ..Default::default() }).is_ok());
        assert!(open(&Serial::default()).is_err());
    }

    /// What an unplugged adapter does on Linux: every read at once, with nothing.
    struct Unplugged(usize);
    impl Read for Unplugged {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            self.0 += 1;
            Ok(0)
        }
    }

    /// A port that is busy for a while (flow control held back) before it takes bytes; for ever when
    /// `busy` is `None`.
    struct Busy {
        busy: Option<u32>,
        taken: Vec<u8>,
    }
    impl Write for Busy {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            match &mut self.busy {
                Some(0) => {
                    // A little at a time.
                    let n = data.len().min(3);
                    self.taken.extend_from_slice(&data[..n]);
                    Ok(n)
                }
                Some(n) => {
                    *n -= 1;
                    if *n % 2 == 0 { Ok(0) } else { Err(std::io::ErrorKind::TimedOut.into()) }
                }
                None => Err(std::io::ErrorKind::TimedOut.into()),
            }
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_busy_port_is_waited_for_and_given_up_with_a_reason() {
        let (to_tx, mut to_rx) = tokio::sync::mpsc::channel(8);
        let (from_tx, mut from_rx) = tokio::sync::mpsc::channel(8);
        to_tx.try_send(ToRemote::Data(b"hello".to_vec())).unwrap();
        drop(to_tx);
        let mut port = Busy { busy: Some(6), taken: Vec::new() };
        feed(&mut port, &mut to_rx, &from_tx);
        assert_eq!(port.taken, b"hello");
        assert!(from_rx.try_recv().is_err(), "nothing went wrong");

        let (to_tx, mut to_rx) = tokio::sync::mpsc::channel(8);
        to_tx.try_send(ToRemote::Data(b"hello".to_vec())).unwrap();
        let mut port = Busy { busy: None, taken: Vec::new() };
        feed(&mut port, &mut to_rx, &from_tx);
        match from_rx.try_recv() {
            Ok(FromRemote::Closed { reason, .. }) => assert!(reason.contains("doesn't take"), "{reason}"),
            other => panic!("it should say why it stopped: {other:?}"),
        }
    }

    #[test]
    fn a_port_that_only_says_nothing_is_closed() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let mut port = Unplugged(0);
        let started = std::time::Instant::now();
        pump(&mut port, &tx);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(port.0 < 10, "it read {} times", port.0);
        match rx.try_recv() {
            Ok(FromRemote::Closed { reason, .. }) => assert!(reason.contains("unplugged"), "{reason}"),
            _ => panic!("it should say the port went away"),
        }
    }
}
