//! `.rvs` v3 replay files, read and write.
//!
//! Layout (little-endian): a 40-byte header, a 76-byte rules header, then per
//! player a 64-byte header followed by two blobs, each zlib-compressed and
//! XOR-obfuscated with `pvs2424`: 8-byte controller edges and 68-byte
//! tick-stamped messages. Padding bytes are ignored on read and written as
//! zero. v1 and v2 are rejected. Reading never panics, whatever the input.

use std::fmt;
use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;

use crate::message::{GameMessage, MessageError};

const MAGIC: &[u8; 4] = b"RPVS";
const KEY: &[u8] = b"pvs2424";
const HEADER_LEN: usize = 40;
const RULES_LEN: usize = 76;
const PLAYER_HEADER_LEN: usize = 64;
const EDGE_LEN: usize = 8;
const MESSAGE_LEN: usize = 68;
const MESSAGE_TEXT_LEN: usize = 64;
/// Upper bound on one decompressed blob, so a corrupt size cannot exhaust memory.
const MAX_BLOB: usize = 256 * 1024 * 1024;

/// A parsed `.rvs` v3 replay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replay {
    /// `YYYY/MM/DD`.
    pub date: String,
    /// `HH:MM:SS`.
    pub time: String,
    /// Length of the Match in Ticks.
    pub duration: i32,
    pub active_at_start: u8,
    /// The agreed seed (`randomSeed`).
    pub seed: u32,
    pub rules: RulesHeader,
    pub players: Vec<PlayerRecord>,
}

/// The 76-byte rules header, without the reserved `futureRules`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesHeader {
    /// Legacy `Rules` enum value (5 Tsu, 6 Fever, 7 Fever15, 8 EndlessFeverVS online).
    pub rule_set: i32,
    pub margin_time: i32,
    pub target_point: i32,
    pub required_chain: i32,
    pub initial_fever_count: i32,
    pub fever_power: i32,
    pub puyo_to_clear: i32,
    pub num_players: i32,
    pub quick_drop: i32,
}

/// One player's header and recorded streams.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerRecord {
    pub name: String,
    pub wins: i16,
    pub online_id: i32,
    pub player_num: u8,
    /// Legacy `PlayerType`: 0 human, 1 CPU, 2 online.
    pub player_type: u8,
    pub character: u8,
    /// Active at start (0 or 1).
    pub active: u8,
    pub colors: u8,
    pub edges: Vec<ControllerEdge>,
    pub messages: Vec<TimedMessage>,
}

/// One controller edge: a button press or release code at a Tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControllerEdge {
    pub tick: i32,
    pub code: u8,
}

/// One game-channel message stamped with the Tick it was recorded at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimedMessage {
    pub tick: i32,
    pub message: GameMessage,
}

/// Why a replay could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RvsError {
    /// Not a replay: wrong magic.
    BadMagic,
    /// A version other than 3 (v1 and v2 are not supported).
    UnsupportedVersion(i16),
    /// Data ended early or a size field is impossible.
    Corrupt(&'static str),
    /// A blob would not decompress to its declared size.
    Decompress(String),
    /// A recorded message is not a valid [`GameMessage`].
    Message(MessageError),
    /// A message does not fit the 64-byte record on write.
    MessageTooLong(String),
}

impl fmt::Display for RvsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic => write!(f, "not an .rvs replay (bad magic)"),
            Self::UnsupportedVersion(v) => {
                write!(f, "unsupported .rvs version {v} (only v3 is read)")
            }
            Self::Corrupt(why) => write!(f, "corrupt .rvs: {why}"),
            Self::Decompress(e) => write!(f, "corrupt .rvs blob: {e}"),
            Self::Message(e) => write!(f, "bad recorded message: {e}"),
            Self::MessageTooLong(t) => write!(f, "message too long for a replay record: {t:?}"),
        }
    }
}

impl std::error::Error for RvsError {}

impl From<MessageError> for RvsError {
    fn from(e: MessageError) -> Self {
        Self::Message(e)
    }
}

fn xor(data: &mut [u8]) {
    for (i, b) in data.iter_mut().enumerate() {
        *b ^= KEY[i % KEY.len()];
    }
}

fn i32_at(d: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]])
}

fn cstr(d: &[u8]) -> String {
    let end = d.iter().position(|&b| b == 0).unwrap_or(d.len());
    d[..end].iter().map(|&b| char::from(b)).collect()
}

fn take<'a>(data: &'a [u8], at: &mut usize, n: usize) -> Result<&'a [u8], RvsError> {
    let end = at
        .checked_add(n)
        .filter(|&e| e <= data.len())
        .ok_or(RvsError::Corrupt("unexpected end of file"))?;
    let out = &data[*at..end];
    *at = end;
    Ok(out)
}

fn inflate(blob: &[u8], size: usize) -> Result<Vec<u8>, RvsError> {
    let mut data = blob.to_vec();
    xor(&mut data);
    let mut out = Vec::new();
    ZlibDecoder::new(&data[..])
        .take(size as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| RvsError::Decompress(e.to_string()))?;
    if out.len() != size {
        return Err(RvsError::Corrupt("blob size differs from its header"));
    }
    Ok(out)
}

fn deflate(raw: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    // Writing to a Vec cannot fail.
    enc.write_all(raw).expect("write to Vec");
    let mut out = enc.finish().expect("finish Vec");
    xor(&mut out);
    out
}

fn size_field(d: &[u8], at: usize, what: &'static str) -> Result<usize, RvsError> {
    usize::try_from(i32_at(d, at))
        .ok()
        .filter(|&n| n <= MAX_BLOB)
        .ok_or(RvsError::Corrupt(what))
}

impl Replay {
    /// Reads a v3 replay.
    pub fn read(data: &[u8]) -> Result<Self, RvsError> {
        let mut at = 0;
        let head = take(data, &mut at, HEADER_LEN)?;
        if &head[..4] != MAGIC {
            return Err(RvsError::BadMagic);
        }
        let version = i16::from_le_bytes([head[4], head[5]]);
        if version != 3 {
            return Err(RvsError::UnsupportedVersion(version));
        }
        let rules = take(data, &mut at, RULES_LEN)?;
        let r = |i: usize| i32_at(rules, i * 4);
        let rules_header = RulesHeader {
            rule_set: r(0),
            margin_time: r(1),
            target_point: r(2),
            required_chain: r(3),
            initial_fever_count: r(4),
            fever_power: r(5),
            puyo_to_clear: r(6),
            num_players: r(7),
            quick_drop: r(8),
        };
        let count = usize::try_from(rules_header.num_players)
            .ok()
            .filter(|&n| n <= 255)
            .ok_or(RvsError::Corrupt("impossible player count"))?;
        let mut players = Vec::new();
        for _ in 0..count {
            let h = take(data, &mut at, PLAYER_HEADER_LEN)?;
            let raw_moves = size_field(h, 48, "movement size")?;
            let raw_msgs = size_field(h, 52, "message size")?;
            let comp_moves = size_field(h, 56, "compressed movement size")?;
            let comp_msgs = size_field(h, 60, "compressed message size")?;
            if raw_moves % EDGE_LEN != 0 || raw_msgs % MESSAGE_LEN != 0 {
                return Err(RvsError::Corrupt(
                    "blob size is not a whole number of records",
                ));
            }
            let moves = take(data, &mut at, comp_moves)?;
            let msgs = take(data, &mut at, comp_msgs)?;
            let moves = if raw_moves == 0 {
                Vec::new()
            } else {
                inflate(moves, raw_moves)?
            };
            let msgs = if raw_msgs == 0 {
                Vec::new()
            } else {
                inflate(msgs, raw_msgs)?
            };
            let edges = moves
                .as_chunks::<EDGE_LEN>()
                .0
                .iter()
                .map(|c| ControllerEdge {
                    tick: i32_at(c, 0),
                    code: c[4],
                })
                .collect();
            let messages = msgs
                .as_chunks::<MESSAGE_LEN>()
                .0
                .iter()
                .map(|c| {
                    let text = &c[4..];
                    let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
                    let text = std::str::from_utf8(&text[..end])
                        .map_err(|_| RvsError::Corrupt("message is not UTF-8"))?;
                    Ok(TimedMessage {
                        tick: i32_at(c, 0),
                        message: GameMessage::parse(text)?,
                    })
                })
                .collect::<Result<Vec<_>, RvsError>>()?;
            players.push(PlayerRecord {
                name: cstr(&h[..32]),
                wins: i16::from_le_bytes([h[32], h[33]]),
                online_id: i32_at(h, 36),
                player_num: h[40],
                player_type: h[41],
                character: h[42],
                active: h[43],
                colors: h[44],
                edges,
                messages,
            });
        }
        Ok(Self {
            date: cstr(&head[6..17]),
            time: cstr(&head[17..26]),
            duration: i32_at(head, 28),
            active_at_start: head[32],
            seed: i32_at(head, 36) as u32,
            rules: rules_header,
            players,
        })
    }

    /// Writes this replay as v3.
    pub fn write(&self) -> Result<Vec<u8>, RvsError> {
        let mut out = vec![0u8; HEADER_LEN];
        out[..4].copy_from_slice(MAGIC);
        out[4..6].copy_from_slice(&3i16.to_le_bytes());
        put_str(&mut out[6..17], &self.date);
        put_str(&mut out[17..26], &self.time);
        out[28..32].copy_from_slice(&self.duration.to_le_bytes());
        out[32] = self.active_at_start;
        out[36..40].copy_from_slice(&self.seed.to_le_bytes());
        let r = &self.rules;
        for v in [
            r.rule_set,
            r.margin_time,
            r.target_point,
            r.required_chain,
            r.initial_fever_count,
            r.fever_power,
            r.puyo_to_clear,
            r.num_players,
            r.quick_drop,
        ] {
            out.extend(v.to_le_bytes());
        }
        out.extend([0u8; 40]);
        for p in &self.players {
            let mut moves = Vec::with_capacity(p.edges.len() * EDGE_LEN);
            for e in &p.edges {
                moves.extend(e.tick.to_le_bytes());
                moves.extend([e.code, 0, 0, 0]);
            }
            let mut msgs = Vec::with_capacity(p.messages.len() * MESSAGE_LEN);
            for m in &p.messages {
                let text = m.message.to_text();
                if text.len() >= MESSAGE_TEXT_LEN {
                    return Err(RvsError::MessageTooLong(text));
                }
                msgs.extend(m.tick.to_le_bytes());
                let mut buf = [0u8; MESSAGE_TEXT_LEN];
                buf[..text.len()].copy_from_slice(text.as_bytes());
                msgs.extend(buf);
            }
            let cm = if moves.is_empty() {
                Vec::new()
            } else {
                deflate(&moves)
            };
            let cs = if msgs.is_empty() {
                Vec::new()
            } else {
                deflate(&msgs)
            };
            let mut h = [0u8; PLAYER_HEADER_LEN];
            put_str(&mut h[..32], &p.name);
            h[32..34].copy_from_slice(&p.wins.to_le_bytes());
            h[36..40].copy_from_slice(&p.online_id.to_le_bytes());
            h[40] = p.player_num;
            h[41] = p.player_type;
            h[42] = p.character;
            h[43] = p.active;
            h[44] = p.colors;
            for (i, n) in [moves.len(), msgs.len(), cm.len(), cs.len()]
                .into_iter()
                .enumerate()
            {
                h[48 + i * 4..52 + i * 4].copy_from_slice(&(n as u32).to_le_bytes());
            }
            out.extend(h);
            out.extend(cm);
            out.extend(cs);
        }
        Ok(out)
    }
}

/// Copies `s` as Latin-1 into `dst`, leaving a NUL terminator.
fn put_str(dst: &mut [u8], s: &str) {
    let room = dst.len() - 1;
    for (d, c) in dst.iter_mut().zip(s.chars().take(room)) {
        *d = u8::try_from(u32::from(c)).unwrap_or(b'?');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Replay {
        Replay {
            date: "2025/06/30".into(),
            time: "00:00:00".into(),
            duration: 2350,
            active_at_start: 2,
            seed: 424_242,
            rules: RulesHeader {
                rule_set: 5,
                margin_time: 192,
                target_point: 70,
                required_chain: 0,
                initial_fever_count: 0,
                fever_power: 100,
                puyo_to_clear: 4,
                num_players: 2,
                quick_drop: 0,
            },
            players: vec![
                PlayerRecord {
                    name: "P1".into(),
                    wins: 1,
                    online_id: 17,
                    player_num: 1,
                    player_type: 0,
                    character: 1,
                    active: 1,
                    colors: 4,
                    edges: vec![
                        ControllerEdge { tick: 5, code: 2 },
                        ControllerEdge { tick: 9, code: 3 },
                    ],
                    messages: vec![
                        TimedMessage {
                            tick: 7,
                            message: GameMessage::Garbage { amount: 6 },
                        },
                        TimedMessage {
                            tick: 8,
                            message: GameMessage::NoGarbage,
                        },
                    ],
                },
                PlayerRecord {
                    name: String::new(),
                    wins: 0,
                    online_id: 2,
                    player_num: 2,
                    player_type: 2,
                    character: 0,
                    active: 0,
                    colors: 4,
                    edges: vec![],
                    messages: vec![],
                },
            ],
        }
    }

    #[test]
    fn write_then_read_round_trips() {
        let r = sample();
        assert_eq!(Replay::read(&r.write().unwrap()).unwrap(), r);
    }

    #[test]
    fn written_file_has_the_documented_layout() {
        let bytes = sample().write().unwrap();
        assert_eq!(&bytes[..4], b"RPVS");
        assert_eq!(&bytes[4..6], &[3, 0]);
        // 40 + 76 header bytes, then the first player's name.
        assert_eq!(&bytes[116..118], b"P1");
        // Message blob of player 1: 2 records of 68 bytes, edges: 2 of 8.
        assert_eq!(i32_at(&bytes, 116 + 48), 16);
        assert_eq!(i32_at(&bytes, 116 + 52), 136);
    }

    #[test]
    fn v1_and_v2_are_rejected_cleanly() {
        for v in [1i16, 2, 4] {
            let mut b = sample().write().unwrap();
            b[4..6].copy_from_slice(&v.to_le_bytes());
            assert!(matches!(Replay::read(&b), Err(RvsError::UnsupportedVersion(x)) if x == v));
        }
    }

    #[test]
    fn corrupt_input_is_an_error_never_a_panic() {
        let good = sample().write().unwrap();
        assert!(matches!(Replay::read(b""), Err(RvsError::Corrupt(_))));
        assert!(matches!(
            Replay::read(b"nope, not a replay at all........................................"),
            Err(RvsError::BadMagic)
        ));
        // Every truncation fails.
        for n in 0..good.len() {
            assert!(
                Replay::read(&good[..n]).is_err(),
                "truncated to {n} should fail"
            );
        }
        // Flipping any single byte must not panic.
        for i in 0..good.len() {
            let mut b = good.clone();
            b[i] ^= 0xFF;
            let _ = Replay::read(&b);
        }
        // Absurd sizes and player counts.
        let mut b = good.clone();
        b[116 + 56..116 + 60].copy_from_slice(&i32::MAX.to_le_bytes());
        assert!(Replay::read(&b).is_err());
        let mut b = good;
        b[40 + 28..40 + 32].copy_from_slice(&(-1i32).to_le_bytes());
        assert!(Replay::read(&b).is_err());
    }

    #[test]
    fn padding_bytes_in_movement_events_are_ignored() {
        let r = sample();
        let mut moves = Vec::new();
        for e in &r.players[0].edges {
            moves.extend(e.tick.to_le_bytes());
            moves.extend([e.code, 0xAA, 0xBB, 0xCC]);
        }
        let mut b = r.write().unwrap();
        // Replace player 1's movement blob (same raw size, new compressed size) and fix the header.
        let comp_old = i32_at(&b, 116 + 56) as usize;
        let new = deflate(&moves);
        b.splice(116 + 64..116 + 64 + comp_old, new.iter().copied());
        b[116 + 56..116 + 60].copy_from_slice(&(new.len() as u32).to_le_bytes());
        assert_eq!(Replay::read(&b).unwrap(), r);
    }
}
