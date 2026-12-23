//! Sensor packets over a USB cord.
//!
//! The board's serial line also carries its normal log text, so packets are framed so they can't be
//! confused with it: `0x00, COBS(packet + CRC-32 LE), 0x00`. COBS removes every zero byte from the
//! frame, and log text never contains a zero byte, so the zeros mark frame edges exactly. A frame
//! whose CRC doesn't match (line noise, a half-sent frame after a reset) is dropped.
//! The same packets as over WiFi go inside, read by [`crate::ruview::parse`].

use crate::ruview::crc32;

/// Longest packet accepted (the largest RuView CSI frame is 20 + 2 * 1024 bytes).
pub const MAX_PACKET: usize = 2100;

/// COBS-encodes `data` (no zero bytes in the output).
pub fn cobs_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 254 + 2);
    let mut code_at = 0;
    out.push(0);
    let mut code = 1u8;
    for &b in data {
        if b == 0 {
            out[code_at] = code;
            code_at = out.len();
            out.push(0);
            code = 1;
        } else {
            out.push(b);
            code += 1;
            if code == 0xFF {
                out[code_at] = code;
                code_at = out.len();
                out.push(0);
                code = 1;
            }
        }
    }
    out[code_at] = code;
    out
}

pub fn cobs_decode(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        let code = data[i];
        if code == 0 {
            return None;
        }
        let end = i + usize::from(code);
        if end > data.len() {
            return None;
        }
        out.extend_from_slice(&data[i + 1..end]);
        i = end;
        if code != 0xFF && i < data.len() {
            out.push(0);
        }
    }
    Some(out)
}

/// One whole frame ready to write to the cord.
pub fn frame(packet: &[u8]) -> Vec<u8> {
    let mut body = packet.to_vec();
    body.extend_from_slice(&crc32(packet).to_le_bytes());
    let mut out = vec![0];
    out.extend(cobs_encode(&body));
    out.push(0);
    out
}

/// What came off the cord.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Packet(Vec<u8>),
    /// A line of the board's own log, for the console view.
    Log(String),
}

/// Splits a serial byte stream into packets and log lines. Feed it bytes as they arrive.
#[derive(Debug, Default)]
pub struct Deframer {
    buf: Vec<u8>,
    /// Frames dropped for a bad CRC or bad COBS: shown as a link-quality number.
    pub dropped: u64,
}

impl Deframer {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Item> {
        let mut out = Vec::new();
        for &b in bytes {
            if b == 0 {
                self.finish(&mut out);
            } else if self.buf.len() < MAX_PACKET * 2 + 16 {
                self.buf.push(b);
            } else {
                // Runaway data with no zero: throw it away rather than grow forever.
                self.buf.clear();
                self.dropped += 1;
            }
        }
        // Log text arrives in lines; hand over complete ones without waiting for a zero.
        while let Some(nl) = self.buf.iter().position(|&c| c == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=nl).collect();
            let text = String::from_utf8_lossy(&line).trim_end().to_string();
            if !text.is_empty() {
                out.push(Item::Log(text));
            }
        }
        out
    }

    fn finish(&mut self, out: &mut Vec<Item>) {
        if self.buf.is_empty() {
            return;
        }
        let chunk = std::mem::take(&mut self.buf);
        match cobs_decode(&chunk) {
            Some(body) if body.len() >= 5 && body.len() <= MAX_PACKET + 4 => {
                let (pkt, crc) = body.split_at(body.len() - 4);
                if crc32(pkt).to_le_bytes() == crc {
                    out.push(Item::Packet(pkt.to_vec()));
                    return;
                }
                self.dropped += 1;
            }
            _ => {
                // Text that happened to end at a frame start: keep it as log if it's printable.
                let text = String::from_utf8_lossy(&chunk).trim().to_string();
                if !text.is_empty() && text.chars().all(|c| !c.is_control() || c == '\t') {
                    out.push(Item::Log(text));
                } else {
                    self.dropped += 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cobs_round_trips_including_long_runs_and_zeros() {
        for data in [vec![], vec![0], vec![0, 0, 0], vec![1, 2, 0, 3], (1..=254).collect::<Vec<u8>>(), (0..=255).cycle().take(1000).collect()] {
            let enc = cobs_encode(&data);
            assert!(!enc.contains(&0), "no zeros inside a frame");
            assert_eq!(cobs_decode(&enc).unwrap(), data);
        }
    }

    #[test]
    fn packets_come_out_whole_between_log_lines() {
        let pkt: Vec<u8> = vec![0x01, 0x00, 0x11, 0xC5, 7, 0, 0, 9, 0];
        let mut stream = b"I (396) main: booting\n".to_vec();
        stream.extend(frame(&pkt));
        stream.extend_from_slice(b"I (406) main: connected\n");
        stream.extend(frame(&pkt));
        let mut d = Deframer::default();
        // Feed it in awkward pieces, as a serial port does.
        let mut got = Vec::new();
        for chunk in stream.chunks(3) {
            got.extend(d.push(chunk));
        }
        let packets: Vec<_> = got.iter().filter(|i| matches!(i, Item::Packet(_))).collect();
        let logs: Vec<_> = got.iter().filter_map(|i| if let Item::Log(s) = i { Some(s.as_str()) } else { None }).collect();
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[0], &Item::Packet(pkt.clone()));
        assert_eq!(logs, vec!["I (396) main: booting", "I (406) main: connected"]);
        assert_eq!(d.dropped, 0);
    }

    #[test]
    fn damaged_frames_are_dropped_not_misread() {
        let mut f = frame(&[1, 2, 3, 4, 5, 6]);
        f[3] ^= 0x40;
        let mut d = Deframer::default();
        let got = d.push(&f);
        assert!(!got.iter().any(|i| matches!(i, Item::Packet(_))));
        assert_eq!(d.dropped, 1);
        // Endless junk with no zero byte doesn't grow memory forever.
        let junk = vec![0xAB; MAX_PACKET * 5];
        d.push(&junk);
        assert!(d.buf.len() <= MAX_PACKET * 2 + 16);
    }

    #[test]
    fn a_real_ruview_packet_survives_the_cord() {
        let mut vitals = 0xC511_0002u32.to_le_bytes().to_vec();
        vitals.resize(32, 0); // zeros inside: exactly what COBS is for
        vitals[4] = 3;
        let mut d = Deframer::default();
        let got = d.push(&frame(&vitals));
        let Item::Packet(p) = &got[0] else { panic!() };
        assert!(matches!(crate::ruview::parse(p).unwrap(), crate::ruview::Packet::Vitals(v) if v.node == 3));
    }
}
