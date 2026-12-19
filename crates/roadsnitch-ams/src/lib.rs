//! Apple Media Service (AMS) client side: what an accessory writes to an
//! iPhone to follow now-playing and control playback, and how to read what
//! comes back. Constants and formats follow Apple's "Apple Media Service
//! Specification" (2014-09-17). No I/O.

#![no_std]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

pub mod gatt {
    pub const SERVICE: u128 = 0x89d3502b_0f36_433a_8ef4_c502ad55f8dc;
    /// Writeable, notifiable.
    pub const REMOTE_COMMAND: u128 = 0x9b3c81d8_57b1_4a8a_b8df_0e56f7ca51c2;
    /// Writeable with response, notifiable.
    pub const ENTITY_UPDATE: u128 = 0x2f7cabce_808d_411f_9a0c_bb92ba96c102;
    /// Readable, writeable.
    pub const ENTITY_ATTRIBUTE: u128 = 0xc6b2f38c_23ab_46d8_a6ab_a3a870bbd5d7;
}

/// AMS-specific ATT error codes.
pub mod att_error {
    /// Wrote Entity Update/Attribute before subscribing to Entity Update.
    pub const INVALID_STATE: u8 = 0xa0;
    pub const INVALID_COMMAND: u8 = 0xa1;
    pub const ABSENT_ATTRIBUTE: u8 = 0xa2;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum RemoteCommand {
    Play = 0,
    Pause = 1,
    TogglePlayPause = 2,
    NextTrack = 3,
    PreviousTrack = 4,
    VolumeUp = 5,
    VolumeDown = 6,
    AdvanceRepeatMode = 7,
    AdvanceShuffleMode = 8,
    SkipForward = 9,
    SkipBackward = 10,
    LikeTrack = 11,
    DislikeTrack = 12,
    BookmarkTrack = 13,
}

impl RemoteCommand {
    const ALL: [RemoteCommand; 14] = {
        use RemoteCommand::*;
        [
            Play,
            Pause,
            TogglePlayPause,
            NextTrack,
            PreviousTrack,
            VolumeUp,
            VolumeDown,
            AdvanceRepeatMode,
            AdvanceShuffleMode,
            SkipForward,
            SkipBackward,
            LikeTrack,
            DislikeTrack,
            BookmarkTrack,
        ]
    };

    pub fn from_u8(value: u8) -> Option<Self> {
        Self::ALL.get(usize::from(value)).copied()
    }

    /// The single byte written to Remote Command.
    pub fn encode(self) -> [u8; 1] {
        [self as u8]
    }
}

/// Decode a Remote Command notification: the commands the active player
/// currently supports. Reserved values are skipped.
pub fn supported_commands(notification: &[u8]) -> impl Iterator<Item = RemoteCommand> + '_ {
    notification
        .iter()
        .filter_map(|b| RemoteCommand::from_u8(*b))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Entity {
    Player = 0,
    Queue = 1,
    Track = 2,
}

pub mod player {
    pub const NAME: u8 = 0;
    pub const PLAYBACK_INFO: u8 = 1;
    pub const VOLUME: u8 = 2;
}

pub mod queue {
    pub const INDEX: u8 = 0;
    pub const COUNT: u8 = 1;
    pub const SHUFFLE_MODE: u8 = 2;
    pub const REPEAT_MODE: u8 = 3;
}

pub mod track {
    pub const ARTIST: u8 = 0;
    pub const ALBUM: u8 = 1;
    pub const TITLE: u8 = 2;
    pub const DURATION: u8 = 3;
}

/// Entity Update write: subscribe to `attributes` of `entity`. Subscribe to
/// Entity Update notifications first, or the iPhone answers Invalid State.
pub fn subscribe(entity: Entity, attributes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + attributes.len());
    out.push(entity as u8);
    out.extend_from_slice(attributes);
    out
}

/// Entity Attribute write: load the full value of one attribute, to read
/// back after an update arrived truncated.
pub fn request_attribute(entity: Entity, attribute: u8) -> [u8; 2] {
    [entity as u8, attribute]
}

const FLAG_TRUNCATED: u8 = 1 << 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Shorter than the three header bytes.
    TooShort(usize),
    UnknownEntity(u8),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::TooShort(n) => write!(f, "entity update of {n} bytes is too short"),
            Error::UnknownEntity(e) => write!(f, "unknown AMS entity {e}"),
        }
    }
}

impl core::error::Error for Error {}

/// One Entity Update notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityUpdate<'a> {
    pub entity: Entity,
    pub attribute: u8,
    /// The value was cut to fit the notification.
    pub truncated: bool,
    pub value: &'a str,
}

impl<'a> EntityUpdate<'a> {
    /// `EntityID ‖ AttributeID ‖ EntityUpdateFlags ‖ value…`, the value
    /// running to the end. Invalid UTF-8 (a truncation can split a code
    /// point) is cut back to its longest valid prefix.
    pub fn parse(data: &'a [u8]) -> Result<Self, Error> {
        let [entity, attribute, flags, value @ ..] = data else {
            return Err(Error::TooShort(data.len()));
        };
        let entity = match entity {
            0 => Entity::Player,
            1 => Entity::Queue,
            2 => Entity::Track,
            e => return Err(Error::UnknownEntity(*e)),
        };
        let value = match core::str::from_utf8(value) {
            Ok(s) => s,
            // The prefix up to `valid_up_to` is UTF-8 by definition, so the
            // default is never taken.
            Err(e) => core::str::from_utf8(&value[..e.valid_up_to()]).unwrap_or_default(),
        };
        Ok(Self {
            entity,
            attribute: *attribute,
            truncated: flags & FLAG_TRUNCATED != 0,
            value,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackState {
    #[default]
    Paused,
    Playing,
    Rewinding,
    FastForwarding,
}

/// Player PlaybackInfo: `state,rate,elapsed` as decimal strings.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PlaybackInfo {
    pub state: PlaybackState,
    pub rate: f32,
    /// Seconds into the track when the value was sent.
    pub elapsed: f32,
}

impl PlaybackInfo {
    /// `None` if the string is not three comma-separated numbers with a
    /// known state.
    pub fn parse(s: &str) -> Option<Self> {
        let mut parts = s.split(',').map(str::trim);
        let state = match parts.next()? {
            "0" => PlaybackState::Paused,
            "1" => PlaybackState::Playing,
            "2" => PlaybackState::Rewinding,
            "3" => PlaybackState::FastForwarding,
            _ => return None,
        };
        let rate = parts.next()?.parse().ok()?;
        let elapsed = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            state,
            rate,
            elapsed,
        })
    }
}

/// What the player is doing, built up from Entity Updates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NowPlaying {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playback: PlaybackInfo,
}

impl NowPlaying {
    /// The Entity Update writes that feed [`NowPlaying::apply`].
    pub fn subscriptions() -> [Vec<u8>; 2] {
        [
            subscribe(Entity::Player, &[player::NAME, player::PLAYBACK_INFO]),
            subscribe(Entity::Track, &[track::ARTIST, track::ALBUM, track::TITLE]),
        ]
    }

    /// Fold one update in. Returns whether anything this struct tracks
    /// changed.
    pub fn apply(&mut self, update: &EntityUpdate<'_>) -> bool {
        let field = match (update.entity, update.attribute) {
            (Entity::Player, player::NAME) => &mut self.app,
            (Entity::Track, track::TITLE) => &mut self.title,
            (Entity::Track, track::ARTIST) => &mut self.artist,
            (Entity::Track, track::ALBUM) => &mut self.album,
            (Entity::Player, player::PLAYBACK_INFO) => {
                let Some(info) = PlaybackInfo::parse(update.value) else {
                    return false;
                };
                let changed = info != self.playback;
                self.playback = info;
                return changed;
            }
            _ => return false,
        };
        if field == update.value {
            return false;
        }
        field.clear();
        field.push_str(update.value);
        true
    }

    pub fn playing(&self) -> bool {
        self.playback.state == PlaybackState::Playing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn remote_commands_match_spec_table() {
        assert_eq!(RemoteCommand::from_u8(0), Some(RemoteCommand::Play));
        assert_eq!(
            RemoteCommand::from_u8(2),
            Some(RemoteCommand::TogglePlayPause)
        );
        assert_eq!(RemoteCommand::from_u8(3), Some(RemoteCommand::NextTrack));
        assert_eq!(
            RemoteCommand::from_u8(13),
            Some(RemoteCommand::BookmarkTrack)
        );
        assert_eq!(RemoteCommand::from_u8(14), None);
        for (i, c) in RemoteCommand::ALL.iter().enumerate() {
            assert_eq!(*c as usize, i);
        }
        assert_eq!(RemoteCommand::NextTrack.encode(), [3]);
    }

    #[test]
    fn supported_skips_reserved() {
        let got: Vec<_> = supported_commands(&[0, 1, 200, 3]).collect();
        assert_eq!(
            got,
            [
                RemoteCommand::Play,
                RemoteCommand::Pause,
                RemoteCommand::NextTrack
            ]
        );
    }

    #[test]
    fn subscribe_layout() {
        assert_eq!(subscribe(Entity::Track, &[0, 2]), [2, 0, 2]);
        assert_eq!(
            NowPlaying::subscriptions(),
            [vec![0, 0, 1], vec![2, 0, 1, 2]]
        );
        assert_eq!(request_attribute(Entity::Track, track::TITLE), [2, 2]);
    }

    #[test]
    fn parses_entity_update() {
        let u = EntityUpdate::parse(b"\x02\x02\x00Blue Monday").unwrap();
        assert_eq!(u.entity, Entity::Track);
        assert_eq!(u.attribute, track::TITLE);
        assert!(!u.truncated);
        assert_eq!(u.value, "Blue Monday");

        let empty = EntityUpdate::parse(&[0, 0, 0]).unwrap();
        assert_eq!(empty.value, "");
        assert!(EntityUpdate::parse(&[0, 0]).is_err());
        assert_eq!(
            EntityUpdate::parse(&[9, 0, 0]),
            Err(Error::UnknownEntity(9))
        );
    }

    #[test]
    fn truncated_value_drops_split_code_point() {
        // "Café" with the two-byte "é" cut after its first byte.
        let u = EntityUpdate::parse(b"\x02\x02\x01Caf\xc3").unwrap();
        assert!(u.truncated);
        assert_eq!(u.value, "Caf");
    }

    #[test]
    fn playback_info() {
        let p = PlaybackInfo::parse("1,1.0,12.5").unwrap();
        assert_eq!(p.state, PlaybackState::Playing);
        assert_eq!(p.rate, 1.0);
        assert_eq!(p.elapsed, 12.5);
        assert_eq!(
            PlaybackInfo::parse("0,0.0,3").unwrap().state,
            PlaybackState::Paused
        );
        assert!(PlaybackInfo::parse("7,1,0").is_none());
        assert!(PlaybackInfo::parse("1,1").is_none());
        assert!(PlaybackInfo::parse("1,1,0,9").is_none());
    }

    #[test]
    fn now_playing_tracks_changes() {
        let mut np = NowPlaying::default();
        assert!(np.apply(&EntityUpdate::parse(b"\x00\x00\x00Spotify").unwrap()));
        assert!(np.apply(&EntityUpdate::parse(b"\x02\x00\x00New Order").unwrap()));
        assert!(np.apply(&EntityUpdate::parse(b"\x00\x01\x001,1.0,0").unwrap()));
        assert!(!np.apply(&EntityUpdate::parse(b"\x00\x01\x001,1.0,0").unwrap()));
        assert!(!np.apply(&EntityUpdate::parse(b"\x01\x00\x003").unwrap()));
        assert_eq!(np.app, "Spotify");
        assert_eq!(np.artist, "New Order");
        assert!(np.playing());
    }
}
