//! Apple Notification Center Service (ANCS) client side: what an iPhone tells
//! an accessory about its notifications, and how to ask for their text.
//! Constants and formats follow Apple's "Apple Notification Center Service
//! Specification" (2014-10-20). No I/O.

#![no_std]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

pub mod gatt {
    pub const SERVICE: u128 = 0x7905f431_b5ce_4e99_a40f_4b1e122d00d0;
    /// Notifiable: [`Event`](super::Event)s.
    pub const NOTIFICATION_SOURCE: u128 = 0x9fbf120d_6301_42d9_8c58_25e699a21dbd;
    /// Writeable with response: [`request`](super::request)s.
    pub const CONTROL_POINT: u128 = 0x69d1d8f3_45e1_49a8_9821_9bbdfdaad9d9;
    /// Notifiable: the answers, for a [`Reader`](super::Reader).
    pub const DATA_SOURCE: u128 = 0x22eac6e9_24d6_4bb5_be44_b36ace7c7bfb;
}

const GET_NOTIFICATION_ATTRIBUTES: u8 = 0;

mod attribute {
    pub const APP: u8 = 0;
    pub const TITLE: u8 = 1;
    pub const SUBTITLE: u8 = 2;
    pub const MESSAGE: u8 = 3;
}

/// What [`request`] asks for, in the order the answer comes back.
const WANTED: [u8; 4] = [
    attribute::APP,
    attribute::TITLE,
    attribute::SUBTITLE,
    attribute::MESSAGE,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Not the length of a Notification Source value.
    Length(usize),
    UnknownEvent(u8),
    /// An answer to something [`request`] does not ask.
    Unexpected,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Length(n) => write!(f, "notification event of {n} bytes"),
            Error::UnknownEvent(e) => write!(f, "unknown ANCS event {e}"),
            Error::Unexpected => f.write_str("answer to another question"),
        }
    }
}

impl core::error::Error for Error {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Added,
    Modified,
    Removed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Other,
    IncomingCall,
    MissedCall,
    Voicemail,
    Social,
    Schedule,
    Email,
    News,
    HealthAndFitness,
    BusinessAndFinance,
    Location,
    Entertainment,
    /// Reserved when the specification was written.
    Unknown(u8),
}

impl From<u8> for Category {
    fn from(value: u8) -> Self {
        match value {
            0 => Self::Other,
            1 => Self::IncomingCall,
            2 => Self::MissedCall,
            3 => Self::Voicemail,
            4 => Self::Social,
            5 => Self::Schedule,
            6 => Self::Email,
            7 => Self::News,
            8 => Self::HealthAndFitness,
            9 => Self::BusinessAndFinance,
            10 => Self::Location,
            11 => Self::Entertainment,
            other => Self::Unknown(other),
        }
    }
}

const FLAG_SILENT: u8 = 1 << 0;
const FLAG_PRE_EXISTING: u8 = 1 << 2;

/// One Notification Source value: something happened to a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub change: Change,
    pub category: Category,
    pub silent: bool,
    /// It was there before we connected.
    pub pre_existing: bool,
    /// Names the notification in a [`request`], while connected.
    pub uid: u32,
}

impl Event {
    /// `EventID ‖ EventFlags ‖ CategoryID ‖ CategoryCount ‖ NotificationUID`,
    /// the last one little-endian.
    pub fn parse(data: &[u8]) -> Result<Self, Error> {
        let &[event, flags, category, _count, a, b, c, d] = data else {
            return Err(Error::Length(data.len()));
        };
        let change = match event {
            0 => Change::Added,
            1 => Change::Modified,
            2 => Change::Removed,
            e => return Err(Error::UnknownEvent(e)),
        };
        Ok(Self {
            change,
            category: category.into(),
            silent: flags & FLAG_SILENT != 0,
            pre_existing: flags & FLAG_PRE_EXISTING != 0,
            uid: u32::from_le_bytes([a, b, c, d]),
        })
    }
}

/// Control Point write: ask for a notification's app and text, each text at
/// most `max` bytes.
pub fn request(uid: u32, max: u16) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(GET_NOTIFICATION_ATTRIBUTES);
    out.extend_from_slice(&uid.to_le_bytes());
    for wanted in WANTED {
        out.push(wanted);
        if wanted != attribute::APP {
            out.extend_from_slice(&max.to_le_bytes());
        }
    }
    out
}

/// The answer to a [`request`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Details {
    pub uid: u32,
    /// The app's bundle identifier.
    pub app: String,
    pub title: String,
    pub subtitle: String,
    pub message: String,
}

/// Puts an answer back together from the pieces it arrives in. Use a new one
/// for each request.
#[derive(Debug, Default)]
pub struct Reader {
    data: Vec<u8>,
}

impl Reader {
    /// Take in one Data Source value. Returns the answer once it is whole.
    pub fn push(&mut self, piece: &[u8]) -> Result<Option<Details>, Error> {
        self.data.extend_from_slice(piece);
        let [command, a, b, c, d, rest @ ..] = &self.data[..] else {
            return Ok(None);
        };
        if *command != GET_NOTIFICATION_ATTRIBUTES {
            return Err(Error::Unexpected);
        }
        let mut details = Details {
            uid: u32::from_le_bytes([*a, *b, *c, *d]),
            ..Details::default()
        };
        let mut rest = rest;
        for wanted in WANTED {
            let [id, low, high, after @ ..] = rest else {
                return Ok(None);
            };
            if *id != wanted {
                return Err(Error::Unexpected);
            }
            let Some((value, after)) =
                after.split_at_checked(u16::from_le_bytes([*low, *high]).into())
            else {
                return Ok(None);
            };
            let value = String::from_utf8_lossy(value).into_owned();
            match wanted {
                attribute::APP => details.app = value,
                attribute::TITLE => details.title = value,
                attribute::SUBTITLE => details.subtitle = value,
                _ => details.message = value,
            }
            rest = after;
        }
        Ok(Some(details))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn event_fields_sit_where_the_specification_puts_them() {
        let event = Event::parse(&[1, 0b0000_0101, 10, 3, 0x78, 0x56, 0x34, 0x12]);
        assert_eq!(
            event,
            Ok(Event {
                change: Change::Modified,
                category: Category::Location,
                silent: true,
                pre_existing: true,
                uid: 0x1234_5678,
            })
        );
    }

    #[test]
    fn other_flags_are_not_taken_for_ours() {
        // Important, positive action, negative action.
        let event = Event::parse(&[0, 0b0001_1010, 1, 1, 0, 0, 0, 0]).unwrap();
        assert_eq!(event.category, Category::IncomingCall);
        assert!(!event.silent && !event.pre_existing);
    }

    #[test]
    fn malformed_events_are_refused() {
        assert_eq!(Event::parse(&[0; 7]), Err(Error::Length(7)));
        assert_eq!(Event::parse(&[0; 9]), Err(Error::Length(9)));
        assert_eq!(
            Event::parse(&[3, 0, 0, 0, 0, 0, 0, 0]),
            Err(Error::UnknownEvent(3))
        );
    }

    #[test]
    fn request_gives_a_length_for_text_only() {
        assert_eq!(
            request(0x1234_5678, 0x0102),
            [
                0, 0x78, 0x56, 0x34, 0x12, 0, 1, 0x02, 0x01, 2, 0x02, 0x01, 3, 0x02, 0x01
            ]
        );
    }

    fn answer() -> Vec<u8> {
        let mut out = vec![0, 7, 0, 0, 0];
        for (id, text) in [(0, "com.app"), (1, "Turn left"), (2, ""), (3, "200 m · é")] {
            out.push(id);
            out.extend_from_slice(&(text.len() as u16).to_le_bytes());
            out.extend_from_slice(text.as_bytes());
        }
        out
    }

    #[test]
    fn answer_is_whole_only_at_its_last_byte_however_it_is_split() {
        let answer = answer();
        for size in 1..=answer.len() {
            let mut reader = Reader::default();
            let mut pieces = answer.chunks(size).peekable();
            while let Some(piece) = pieces.next() {
                let got = reader.push(piece).unwrap();
                assert_eq!(got.is_some(), pieces.peek().is_none(), "pieces of {size}");
                if let Some(details) = got {
                    assert_eq!(details.uid, 7);
                    assert_eq!(details.app, "com.app");
                    assert_eq!(details.title, "Turn left");
                    assert_eq!(details.subtitle, "");
                    assert_eq!(details.message, "200 m · é");
                }
            }
        }
    }

    #[test]
    fn answers_to_other_questions_are_refused() {
        assert_eq!(
            Reader::default().push(&[1, 0, 0, 0, 0]),
            Err(Error::Unexpected)
        );
        assert_eq!(
            Reader::default().push(&[0, 0, 0, 0, 0, 5, 0, 0]),
            Err(Error::Unexpected)
        );
    }
}
