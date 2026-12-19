//! The game-channel codec: typed [`GameMessage`]s and their `|`-separated
//! decimal text form, as Legacy peers (Build 31) send and parse them.
//!
//! `update|` uses only Build 31's order,
//! `update|<character>|<rematching>|<seed>|<wins>`, and the seed is read only
//! when `rematching` is 1. This is a codec format, not a Legacy Rule.

use std::fmt;

/// A game-channel message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameMessage {
    /// `select|<character>`
    Select { character: i32 },
    /// `choice|<character>`
    Choice { character: i32 },
    /// `rematch|<seed>|<wins>|<id1>|<id2>...`
    Rematch {
        seed: i32,
        wins: i32,
        peer_ids: Vec<i32>,
    },
    /// `update|<character>|<rematching>|<seed>|<wins>`. `seed` is `Some` only
    /// when `rematching` is true; writing a `None` seed emits `0`.
    Update {
        character: i32,
        rematching: bool,
        seed: Option<i32>,
        wins: i32,
    },
    /// `spectate|...`, the board-state dump for late joiners.
    Spectate(Box<SpectateState>),
    /// `m|...`, the falling pair mirrored while moving.
    Move(Move),
    /// `q|x1|y1|x2|y2`, quick drop.
    QuickDrop { positions: [(i32, i32); 2] },
    /// `p|...`, a pair committed to the field.
    Place(Place),
    /// `g|<amount>`, garbage dropped after a turn resolved.
    Garbage { amount: i32 },
    /// `n`, no garbage dropped.
    NoGarbage,
    /// `d`, flow-control ack.
    Ack,
    /// `fo`, garbage offset happened.
    FeverOffset,
    /// `fe`, fever ends.
    FeverEnd,
    /// `fc`, fever continues.
    FeverContinue,
    /// `l`, top-out.
    Lose,
    /// `o`, reply to `l`.
    LoseAck,
    /// `s|<n>`, fever spice menu selection.
    SpiceSelect { index: i32 },
    /// `c|<n>`, fever colour menu selection.
    ColourSelect { index: i32 },
}

/// Payload of `m|`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub match_timer: i32,
    pub positions: [(i32, i32); 4],
    pub big_color: i32,
    pub rotation: i32,
    pub rotate_counter: i32,
    pub fall_counter: i32,
    pub flip_counter: i32,
    pub score_val: i32,
    pub turns: i32,
    pub down: i32,
}

/// Payload of `p|`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub color1: i32,
    pub color2: i32,
    pub color_big: i32,
    pub positions: [(i32, i32); 4],
    pub score_val: i32,
    pub drop_bonus: i32,
    pub margin_timer: i32,
    pub divider: i32,
    pub bonus_eq: i32,
}

/// Payload of `spectate|`, in Build 31's writer order. Field strings are kept
/// without the trailing space the wire form puts before the next `|`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpectateState {
    pub phase: i32,
    pub field: String,
    pub fever_mode: i32,
    pub fever_field: String,
    pub fever_count: i32,
    pub seed: i32,
    pub fever_rng_called: i32,
    pub turns: i32,
    pub colors: i32,
    pub margin_timer: i32,
    pub chain: i32,
    pub current_fever_chain: i32,
    pub normal_garbage_queue: i32,
    pub predicted_chain: i32,
    pub all_clear: i32,
}

/// Why a text could not be read as a [`GameMessage`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageError {
    Empty,
    UnknownKind(String),
    FieldCount {
        kind: &'static str,
        expected: &'static str,
        got: usize,
    },
    BadNumber {
        kind: &'static str,
        text: String,
    },
}

impl fmt::Display for MessageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "empty message"),
            Self::UnknownKind(k) => write!(f, "unknown message kind {k:?}"),
            Self::FieldCount {
                kind,
                expected,
                got,
            } => write!(f, "`{kind}` expects {expected} fields, got {got}"),
            Self::BadNumber { kind, text } => write!(f, "`{kind}`: {text:?} is not a number"),
        }
    }
}

impl std::error::Error for MessageError {}

fn nums(kind: &'static str, items: &[&str]) -> Result<Vec<i32>, MessageError> {
    items
        .iter()
        .map(|s| {
            s.parse::<i32>().map_err(|_| MessageError::BadNumber {
                kind,
                text: (*s).to_owned(),
            })
        })
        .collect()
}

fn exact(
    kind: &'static str,
    items: &[&str],
    want: usize,
    expected: &'static str,
) -> Result<Vec<i32>, MessageError> {
    if items.len() != want {
        return Err(MessageError::FieldCount {
            kind,
            expected,
            got: items.len(),
        });
    }
    nums(kind, items)
}

fn bare(kind: &'static str, items: &[&str]) -> Result<(), MessageError> {
    if items.is_empty() {
        Ok(())
    } else {
        Err(MessageError::FieldCount {
            kind,
            expected: "0",
            got: items.len(),
        })
    }
}

fn pos<const N: usize>(v: &[i32]) -> [(i32, i32); N] {
    std::array::from_fn(|i| (v[2 * i], v[2 * i + 1]))
}

impl GameMessage {
    /// Reads one message from its wire text.
    pub fn parse(text: &str) -> Result<Self, MessageError> {
        if text.is_empty() {
            return Err(MessageError::Empty);
        }
        let mut parts = text.split('|');
        let kind = parts.next().unwrap_or_default();
        let rest: Vec<&str> = parts.collect();
        Ok(match kind {
            "select" => {
                let v = exact("select", &rest, 1, "1")?;
                Self::Select { character: v[0] }
            }
            "choice" => {
                let v = exact("choice", &rest, 1, "1")?;
                Self::Choice { character: v[0] }
            }
            "rematch" => {
                if rest.len() < 2 {
                    return Err(MessageError::FieldCount {
                        kind: "rematch",
                        expected: "at least 2",
                        got: rest.len(),
                    });
                }
                let v = nums("rematch", &rest)?;
                Self::Rematch {
                    seed: v[0],
                    wins: v[1],
                    peer_ids: v[2..].to_vec(),
                }
            }
            "update" => {
                let v = exact("update", &rest, 4, "4")?;
                let rematching = v[1] == 1;
                Self::Update {
                    character: v[0],
                    rematching,
                    seed: rematching.then_some(v[2]),
                    wins: v[3],
                }
            }
            "spectate" => Self::Spectate(Box::new(parse_spectate(&rest)?)),
            "m" => {
                let v = exact("m", &rest, 17, "17")?;
                Self::Move(Move {
                    match_timer: v[0],
                    positions: pos(&v[1..9]),
                    big_color: v[9],
                    rotation: v[10],
                    rotate_counter: v[11],
                    fall_counter: v[12],
                    flip_counter: v[13],
                    score_val: v[14],
                    turns: v[15],
                    down: v[16],
                })
            }
            "q" => {
                let v = exact("q", &rest, 4, "4")?;
                Self::QuickDrop { positions: pos(&v) }
            }
            "p" => {
                let v = exact("p", &rest, 16, "16")?;
                Self::Place(Place {
                    color1: v[0],
                    color2: v[1],
                    color_big: v[2],
                    positions: pos(&v[3..11]),
                    score_val: v[11],
                    drop_bonus: v[12],
                    margin_timer: v[13],
                    divider: v[14],
                    bonus_eq: v[15],
                })
            }
            "g" => {
                let v = exact("g", &rest, 1, "1")?;
                Self::Garbage { amount: v[0] }
            }
            "s" => {
                let v = exact("s", &rest, 1, "1")?;
                Self::SpiceSelect { index: v[0] }
            }
            "c" => {
                let v = exact("c", &rest, 1, "1")?;
                Self::ColourSelect { index: v[0] }
            }
            "n" => bare("n", &rest).map(|()| Self::NoGarbage)?,
            "d" => bare("d", &rest).map(|()| Self::Ack)?,
            "fo" => bare("fo", &rest).map(|()| Self::FeverOffset)?,
            "fe" => bare("fe", &rest).map(|()| Self::FeverEnd)?,
            "fc" => bare("fc", &rest).map(|()| Self::FeverContinue)?,
            "l" => bare("l", &rest).map(|()| Self::Lose)?,
            "o" => bare("o", &rest).map(|()| Self::LoseAck)?,
            other => return Err(MessageError::UnknownKind(other.to_owned())),
        })
    }

    /// The wire text of this message.
    pub fn to_text(&self) -> String {
        fn join(kind: &str, v: &[i32]) -> String {
            let mut s = kind.to_owned();
            for n in v {
                s.push('|');
                s.push_str(&n.to_string());
            }
            s
        }
        fn flat(p: &[(i32, i32)]) -> Vec<i32> {
            p.iter().flat_map(|&(x, y)| [x, y]).collect()
        }
        match self {
            Self::Select { character } => join("select", &[*character]),
            Self::Choice { character } => join("choice", &[*character]),
            Self::Rematch {
                seed,
                wins,
                peer_ids,
            } => {
                let mut v = vec![*seed, *wins];
                v.extend(peer_ids);
                join("rematch", &v)
            }
            Self::Update {
                character,
                rematching,
                seed,
                wins,
            } => join(
                "update",
                &[
                    *character,
                    i32::from(*rematching),
                    seed.unwrap_or_default(),
                    *wins,
                ],
            ),
            Self::Spectate(s) => spectate_text(s),
            Self::Move(m) => {
                let mut v = vec![m.match_timer];
                v.extend(flat(&m.positions));
                v.extend([
                    m.big_color,
                    m.rotation,
                    m.rotate_counter,
                    m.fall_counter,
                    m.flip_counter,
                    m.score_val,
                    m.turns,
                    m.down,
                ]);
                join("m", &v)
            }
            Self::QuickDrop { positions } => join("q", &flat(positions)),
            Self::Place(p) => {
                let mut v = vec![p.color1, p.color2, p.color_big];
                v.extend(flat(&p.positions));
                v.extend([
                    p.score_val,
                    p.drop_bonus,
                    p.margin_timer,
                    p.divider,
                    p.bonus_eq,
                ]);
                join("p", &v)
            }
            Self::Garbage { amount } => join("g", &[*amount]),
            Self::NoGarbage => "n".into(),
            Self::Ack => "d".into(),
            Self::FeverOffset => "fo".into(),
            Self::FeverEnd => "fe".into(),
            Self::FeverContinue => "fc".into(),
            Self::Lose => "l".into(),
            Self::LoseAck => "o".into(),
            Self::SpiceSelect { index } => join("s", &[*index]),
            Self::ColourSelect { index } => join("c", &[*index]),
        }
    }
}

fn parse_spectate(rest: &[&str]) -> Result<SpectateState, MessageError> {
    // Writer: 15 fields after the kind, each followed by `|`, so one empty
    // trailing item is allowed.
    let items = match rest.split_last() {
        Some((&"", head)) => head,
        _ => rest,
    };
    if items.len() != 15 {
        return Err(MessageError::FieldCount {
            kind: "spectate",
            expected: "15",
            got: items.len(),
        });
    }
    let n = |i: usize| nums("spectate", &items[i..=i]).map(|v| v[0]);
    Ok(SpectateState {
        phase: n(0)?,
        field: items[1].trim_end().to_owned(),
        fever_mode: n(2)?,
        fever_field: items[3].trim_end().to_owned(),
        fever_count: n(4)?,
        seed: n(5)?,
        fever_rng_called: n(6)?,
        turns: n(7)?,
        colors: n(8)?,
        margin_timer: n(9)?,
        chain: n(10)?,
        current_fever_chain: n(11)?,
        normal_garbage_queue: n(12)?,
        predicted_chain: n(13)?,
        all_clear: n(14)?,
    })
}

fn spectate_text(s: &SpectateState) -> String {
    format!(
        "spectate|{}|{} |{}|{} |{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|",
        s.phase,
        s.field,
        s.fever_mode,
        s.fever_field,
        s.fever_count,
        s.seed,
        s.fever_rng_called,
        s.turns,
        s.colors,
        s.margin_timer,
        s.chain,
        s.current_fever_chain,
        s.normal_garbage_queue,
        s.predicted_chain,
        s.all_clear
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wire texts taken from the committed `.rvs` fixtures (m, p, q, g, c) or
    /// Legacy's writers (the rest). Each must parse and write back unchanged.
    #[test]
    fn every_message_type_round_trips_its_wire_text() {
        let texts = [
            "select|3",
            "choice|12",
            "rematch|123456|2|1|2|3",
            "rematch|5|0",
            "update|4|0|0|2",
            "update|4|1|777|2",
            "m|123|2|11|2|12|-10|-10|-10|-10|0|0|0|2|0|0|0|0",
            "q|2|11|2|10",
            "p|0|2|0|0|0|0|1|-10|-10|-10|-10|13|13|158|2|0",
            "g|16",
            "n",
            "d",
            "fo",
            "fe",
            "fc",
            "l",
            "o",
            "s|2",
            "c|4",
            "spectate|1|000000000 |0|111 |3|555|2|7|4|120|1|0|9|2|0|",
        ];
        for t in texts {
            let m = GameMessage::parse(t).unwrap_or_else(|e| panic!("{t}: {e}"));
            assert_eq!(m.to_text(), t);
        }
    }

    #[test]
    fn move_and_place_fields_are_typed() {
        let GameMessage::Place(p) =
            GameMessage::parse("p|0|2|0|0|0|0|1|-10|-10|-10|-10|13|13|158|2|0").unwrap()
        else {
            panic!("not a place");
        };
        assert_eq!((p.color1, p.color2, p.color_big), (0, 2, 0));
        assert_eq!(p.positions, [(0, 0), (0, 1), (-10, -10), (-10, -10)]);
        assert_eq!((p.score_val, p.drop_bonus), (13, 13));
        assert_eq!((p.margin_timer, p.divider, p.bonus_eq), (158, 2, 0));
        let GameMessage::Move(m) =
            GameMessage::parse("m|123|2|11|2|12|-10|-10|-10|-10|0|0|0|2|0|0|0|0").unwrap()
        else {
            panic!("not a move");
        };
        assert_eq!(m.match_timer, 123);
        assert_eq!(m.positions[1], (2, 12));
        assert_eq!(m.fall_counter, 2);
    }

    #[test]
    fn build31_update_order_reads_rematching_before_seed() {
        // character 4, rematching 1, seed 777, wins 2
        assert_eq!(
            GameMessage::parse("update|4|1|777|2").unwrap(),
            GameMessage::Update {
                character: 4,
                rematching: true,
                seed: Some(777),
                wins: 2
            }
        );
        // v32 order would read seed 777 as the flag; Build 31 does not.
        assert_eq!(
            GameMessage::parse("update|4|0|777|2").unwrap(),
            GameMessage::Update {
                character: 4,
                rematching: false,
                seed: None,
                wins: 2
            }
        );
        // Only the literal 1 means rematching.
        assert!(matches!(
            GameMessage::parse("update|4|2|777|2").unwrap(),
            GameMessage::Update {
                rematching: false,
                seed: None,
                ..
            }
        ));
    }

    #[test]
    fn update_without_rematching_writes_a_zero_seed() {
        let m = GameMessage::Update {
            character: 1,
            rematching: false,
            seed: None,
            wins: 3,
        };
        assert_eq!(m.to_text(), "update|1|0|0|3");
    }

    #[test]
    fn spectate_fields_are_typed() {
        let GameMessage::Spectate(s) =
            GameMessage::parse("spectate|1|000000000 |0|111 |3|555|2|7|4|120|1|0|9|2|0|").unwrap()
        else {
            panic!("not spectate");
        };
        assert_eq!(
            (s.phase, s.field.as_str(), s.fever_field.as_str()),
            (1, "000000000", "111")
        );
        assert_eq!((s.fever_count, s.seed, s.turns, s.colors), (3, 555, 7, 4));
        assert_eq!(
            (s.normal_garbage_queue, s.predicted_chain, s.all_clear),
            (9, 2, 0)
        );
    }

    #[test]
    fn malformed_text_is_an_error_not_a_panic() {
        for t in [
            "",
            "zzz",
            "g",
            "g|x",
            "g|1|2",
            "p|1|2",
            "update|1|2",
            "n|1",
            "m|1",
            "spectate|1|2",
            "rematch|1",
            "select|99999999999",
        ] {
            assert!(GameMessage::parse(t).is_err(), "{t:?} should fail");
        }
    }
}
