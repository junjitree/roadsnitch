//! DataCommunicationService: the screen templates the TFT renders.

use alloc::vec::Vec;

use crate::Error;

pub mod decode;

const MYSTERY_BOX: u8 = 0x01;
const POP_UP: u8 = 0x02;
const ACTIVE_INDICATORS: u8 = 0x03;
const REQUEST_APP_MODE: u8 = 0x0a;

const BODY_MENU: u8 = 0x01;
const BODY_LIVE: u8 = 0x02;

/// Byte limit for headers and content lines.
pub const LINE_MAX: usize = 30;
/// Byte limit for popup text.
pub const POPUP_MAX: usize = 90;

/// Colour slots. The app defines their RGB values with
/// [`Assignments::color`](crate::assignment::Assignments::color).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Color {
    PureWhite = 0,
    PureBlack,
    Negative,
    Positive,
    GreenLight,
    Green,
    GreenDark,
    PurpleLight,
    Purple,
    PurpleDark,
    BlueLight,
    Blue,
    BlueDark,
    OrangeLight,
    Orange,
    OrangeDark,
    GreyLight,
    Grey,
    GreyDark,
}

impl Color {
    /// Every colour, in ID order.
    pub const ALL: [Color; 19] = [
        Color::PureWhite,
        Color::PureBlack,
        Color::Negative,
        Color::Positive,
        Color::GreenLight,
        Color::Green,
        Color::GreenDark,
        Color::PurpleLight,
        Color::Purple,
        Color::PurpleDark,
        Color::BlueLight,
        Color::Blue,
        Color::BlueDark,
        Color::OrangeLight,
        Color::Orange,
        Color::OrangeDark,
        Color::GreyLight,
        Color::Grey,
        Color::GreyDark,
    ];
}

impl TryFrom<u8> for Color {
    type Error = Error;

    fn try_from(value: u8) -> Result<Self, Error> {
        Color::ALL
            .get(usize::from(value))
            .copied()
            .ok_or(Error::Unknown {
                field: "colour",
                value,
            })
    }
}

/// An icon ID. Values are reused per context, so the constants below are
/// grouped by where they are valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Icon(pub u8);

impl Icon {
    pub const NONE: Icon = Icon(0);

    /// Action glyphs on a live screen.
    pub const LIVE_ARROW_LEFT: Icon = Icon(1);
    pub const LIVE_ARROW_RIGHT: Icon = Icon(2);
    /// Action contents on a live screen.
    pub const LIVE_PLAY: Icon = Icon(3);
    pub const LIVE_PAUSE: Icon = Icon(4);
    pub const LIVE_NEXT: Icon = Icon(5);
    pub const LIVE_CANCEL: Icon = Icon(1);
    pub const LIVE_RETRY: Icon = Icon(6);
    pub const LIVE_ACCEPT: Icon = Icon(9);
    pub const LIVE_VOLUME_UP: Icon = Icon(11);
    pub const LIVE_NEGATIVE: Icon = Icon(15);

    /// Arrows on a menu screen.
    pub const MENU_ARROW_LEFT: Icon = Icon(1);
    pub const MENU_ARROW_RIGHT: Icon = Icon(2);
    pub const MENU_ARROW_UP: Icon = Icon(3);
    pub const MENU_ARROW_DOWN: Icon = Icon(4);

    /// Content icons.
    pub const NAVIGATION: Icon = Icon(2);
    pub const MUSIC: Icon = Icon(3);
    pub const ACTIVE_MUSIC: Icon = Icon(94);
    pub const ACTIVE_NAVIGATION: Icon = Icon(92);
    pub const CANCEL: Icon = Icon(101);
    pub const NAVIGATION_ENDED: Icon = Icon(102);
    pub const MUSIC_PLAYER: Icon = Icon(111);
    pub const SEARCH: Icon = Icon(6);
    pub const LOADING: Icon = Icon(89);
    pub const FAVORITE_PLACE: Icon = Icon(96);
    /// The official app's VOLUME_STATIC and VOLUME_LEVEL_0.
    pub const WEATHER_SUNNY: Icon = Icon(10);
    /// A clear night.
    pub const WEATHER_CLEAR: Icon = Icon(11);
    pub const WEATHER_SUN_AND_CLOUD: Icon = Icon(12);
    pub const WEATHER_CLOUDY: Icon = Icon(13);
    pub const WEATHER_RAIN: Icon = Icon(14);
    pub const WEATHER_STORM: Icon = Icon(15);
    pub const WEATHER_SNOW: Icon = Icon(16);
    pub const WEATHER_FOG: Icon = Icon(17);
    pub const FORECAST: Icon = Icon(90);
    pub const NO_WEATHER: Icon = Icon(91);
    pub const VOLUME: Icon = Icon(117);
    pub const VOLUME_NONE: Icon = Icon(118);

    /// Turn-by-turn content icons. An unsuffixed name is the right-hand
    /// icon, `_LEFT` its mirror.
    pub const TURN_STRAIGHT: Icon = Icon(39);
    pub const TURN_ARRIVE: Icon = Icon(40);
    pub const TURN_DEPART: Icon = Icon(41);
    pub const TURN_MERGE: Icon = Icon(42);
    pub const TURN_RIGHT: Icon = Icon(44);
    pub const TURN_SHARP_RIGHT: Icon = Icon(45);
    pub const TURN_SLIGHT_RIGHT: Icon = Icon(46);
    pub const TURN_UTURN: Icon = Icon(47);
    pub const TURN_FORK_RIGHT: Icon = Icon(48);
    pub const TURN_ROUNDABOUT: Icon = Icon(49);
    pub const TURN_RAMP_RIGHT: Icon = Icon(50);
    pub const TURN_ROUNDABOUT_EXIT: Icon = Icon(51);
    pub const TURN_ARRIVE_RIGHT: Icon = Icon(52);
    pub const TURN_LEFT: Icon = Icon(53);
    pub const TURN_SHARP_LEFT: Icon = Icon(54);
    pub const TURN_SLIGHT_LEFT: Icon = Icon(55);
    pub const TURN_UTURN_LEFT: Icon = Icon(56);
    pub const TURN_FORK_LEFT: Icon = Icon(57);
    pub const TURN_ROUNDABOUT_LEFT: Icon = Icon(58);
    pub const TURN_RAMP_LEFT: Icon = Icon(59);
    pub const TURN_ROUNDABOUT_EXIT_LEFT: Icon = Icon(60);
    pub const TURN_ARRIVE_LEFT: Icon = Icon(61);
    /// Roundabout with a numbered exit: exit `n` (1–8) is this plus `n - 1`.
    pub const TURN_ROUNDABOUT_1: Icon = Icon(62);
    /// The `_LEFT` set of numbered exits, laid out the same way.
    pub const TURN_ROUNDABOUT_1_LEFT: Icon = Icon(70);
    pub const TURN_FERRY: Icon = Icon(78);
}

/// A text field and its colour.
#[derive(Debug, Clone, Copy)]
pub struct Text<'a> {
    pub text: &'a str,
    pub color: Color,
}

/// An icon with its tint.
#[derive(Debug, Clone, Copy)]
pub struct Tinted {
    pub icon: Icon,
    pub tint: Color,
}

/// A live-screen or popup action: a glyph, the icon inside it, and a
/// background.
#[derive(Debug, Clone, Copy)]
pub struct Action {
    pub icon: Tinted,
    pub content: Tinted,
    pub bg: Color,
}

/// One-byte request IDs for screen commands, starting at 0 and wrapping.
#[derive(Debug, Default)]
pub struct ScreenIds {
    next: u8,
}

impl ScreenIds {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn take(&mut self) -> u8 {
        let id = self.next;
        self.next = self.next.wrapping_add(1);
        id
    }
}

/// The longest prefix of `s` of whole code points within `max` UTF-8 bytes.
fn truncate(s: &str, max: usize) -> &str {
    let mut end = 0;
    for (i, c) in s.char_indices() {
        if i + c.len_utf8() > max {
            break;
        }
        end = i + c.len_utf8();
    }
    &s[..end]
}

fn put_text(out: &mut Vec<u8>, text: Option<Text<'_>>, max: usize) {
    match text.map(|t| (truncate(t.text, max), t.color)) {
        Some((s, color)) if !s.is_empty() => {
            // `max` stays below 256, so the length fits its byte.
            out.push(s.len() as u8);
            out.extend_from_slice(s.as_bytes());
            out.push(color as u8);
        }
        _ => out.push(0),
    }
}

fn put_tinted(out: &mut Vec<u8>, icon: Option<Tinted>) {
    match icon {
        Some(t) if t.icon != Icon::NONE => out.extend_from_slice(&[t.icon.0, t.tint as u8]),
        _ => out.push(Icon::NONE.0),
    }
}

fn put_action(out: &mut Vec<u8>, action: Option<Action>) {
    match action {
        Some(a) if a.icon.icon != Icon::NONE => out.extend_from_slice(&[
            a.icon.icon.0,
            a.icon.tint as u8,
            a.content.icon.0,
            a.content.tint as u8,
            a.bg as u8,
        ]),
        _ => out.push(Icon::NONE.0),
    }
}

fn put_header(out: &mut Vec<u8>, id: u8, bg: Color, header: Option<Text<'_>>, body: u8) {
    out.extend_from_slice(&[MYSTERY_BOX, id, bg as u8]);
    put_text(out, header, LINE_MAX);
    out.push(body);
}

/// A full screen with a header, two text lines and left/right actions:
/// the music player's layout.
#[derive(Debug, Clone, Copy)]
pub struct LiveScreen<'a> {
    pub header_bg: Color,
    pub header: Option<Text<'a>>,
    pub body_bg: Color,
    pub left: Option<Action>,
    pub right: Option<Action>,
    pub content_bg: Color,
    pub content_icon: Option<Tinted>,
    pub line1: Option<Text<'a>>,
    pub line2: Option<Text<'a>>,
}

impl LiveScreen<'_> {
    pub fn encode(&self, id: u8) -> Vec<u8> {
        let mut out = Vec::new();
        put_header(&mut out, id, self.header_bg, self.header, BODY_LIVE);
        out.push(self.body_bg as u8);
        put_action(&mut out, self.left);
        put_action(&mut out, self.right);
        out.push(self.content_bg as u8);
        put_tinted(&mut out, self.content_icon);
        put_text(&mut out, self.line1, LINE_MAX);
        put_text(&mut out, self.line2, LINE_MAX);
        out
    }
}

/// A full screen with up/down/left/right arrows and two text lines.
#[derive(Debug, Clone, Copy)]
pub struct MenuScreen<'a> {
    pub header_bg: Color,
    pub header: Option<Text<'a>>,
    pub body_bg: Color,
    pub up: Option<Tinted>,
    pub down: Option<Tinted>,
    pub left: Option<Tinted>,
    pub right: Option<Tinted>,
    pub content_icon: Option<Tinted>,
    pub line1: Option<Text<'a>>,
    pub line2: Option<Text<'a>>,
}

impl MenuScreen<'_> {
    pub fn encode(&self, id: u8) -> Vec<u8> {
        let mut out = Vec::new();
        put_header(&mut out, id, self.header_bg, self.header, BODY_MENU);
        out.push(self.body_bg as u8);
        for arrow in [self.up, self.down, self.left, self.right] {
            put_tinted(&mut out, arrow);
        }
        put_tinted(&mut out, self.content_icon);
        put_text(&mut out, self.line1, LINE_MAX);
        put_text(&mut out, self.line2, LINE_MAX);
        out
    }
}

/// An overlay with an icon, text and up to two actions.
#[derive(Debug, Clone, Copy)]
pub struct Popup<'a> {
    pub bg: Color,
    pub icon: Option<Tinted>,
    pub text: Option<Text<'a>>,
    /// Both actions, or the left one alone: the TFT has no right-only form.
    pub actions: Option<(Action, Option<Action>)>,
}

impl Popup<'_> {
    pub fn encode(&self, id: u8) -> Vec<u8> {
        let mut out = alloc::vec![POP_UP, id, self.bg as u8];
        put_tinted(&mut out, self.icon);
        put_text(&mut out, self.text, POPUP_MAX);
        if let Some((left, right)) = self.actions {
            put_action(&mut out, Some(left));
            put_action(&mut out, right);
        }
        out
    }
}

/// The empty popup sent when (re)starting projection.
pub fn empty_popup(id: u8) -> Vec<u8> {
    alloc::vec![POP_UP, id, 0, 0, 0]
}

/// Status icon bits for [`active_indicators`].
pub mod indicator {
    pub const PHONE: u8 = 0x01;
    pub const NAVIGATION: u8 = 0x02;
    pub const MUSIC: u8 = 0x04;
    pub const MESSAGE: u8 = 0x08;
    pub const MUTE: u8 = 0x10;
    pub const NO_NETWORK: u8 = 0x20;
}

/// Show the status icons in `bits` (see [`indicator`]).
pub fn active_indicators(id: u8, bits: u8) -> Vec<u8> {
    alloc::vec![ACTIVE_INDICATORS, id, 0, bits]
}

/// Ask the dash to switch to the app's screens.
pub fn request_app_mode(id: u8) -> Vec<u8> {
    alloc::vec![REQUEST_APP_MODE, id]
}

/// Bits of the Vehicle Information display-capability byte, from
/// `docs/protocol.md`.
pub mod capability {
    /// Indicator icons (`active_indicators`).
    pub const INDICATOR: u8 = 0x01;
    /// Popups.
    pub const POPUP: u8 = 0x02;
    /// Live and menu screens.
    pub const SCREEN: u8 = 0x04;
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn t(text: &str) -> Option<Text<'_>> {
        Some(Text {
            text,
            color: Color::PureWhite,
        })
    }

    fn action(content: Icon) -> Action {
        Action {
            icon: Tinted {
                icon: Icon::LIVE_ARROW_LEFT,
                tint: Color::Grey,
            },
            content: Tinted {
                icon: content,
                tint: Color::PureWhite,
            },
            bg: Color::GreyDark,
        }
    }

    #[test]
    fn truncates_on_code_point_boundaries() {
        assert_eq!(truncate("abc", 3), "abc");
        assert_eq!(truncate("abcd", 3), "abc");
        // "é" is two bytes: it does not fit in the one byte left.
        assert_eq!(truncate("abé", 3), "ab");
        assert_eq!(truncate("", 3), "");
    }

    #[test]
    fn empty_text_is_one_zero_byte() {
        let mut out = Vec::new();
        put_text(&mut out, t(""), LINE_MAX);
        put_text(&mut out, None, LINE_MAX);
        assert_eq!(out, [0, 0]);
    }

    #[test]
    fn live_screen_music_layout() {
        let screen = LiveScreen {
            header_bg: Color::Green,
            header: t("Spotify"),
            body_bg: Color::PureBlack,
            left: Some(action(Icon::LIVE_PAUSE)),
            right: Some(action(Icon::LIVE_NEXT)),
            content_bg: Color::PureBlack,
            content_icon: None,
            line1: t("Song"),
            line2: t("Band"),
        };
        let mut want = vec![0x01, 0x07, 0x05, 7];
        want.extend_from_slice(b"Spotify");
        want.extend_from_slice(&[0x00, 0x02, 0x01]);
        want.extend_from_slice(&[0x01, 0x11, 0x04, 0x00, 0x12]);
        want.extend_from_slice(&[0x01, 0x11, 0x05, 0x00, 0x12]);
        want.extend_from_slice(&[0x01, 0x00, 4]);
        want.extend_from_slice(b"Song");
        want.extend_from_slice(&[0x00, 4]);
        want.extend_from_slice(b"Band");
        want.push(0x00);
        assert_eq!(screen.encode(7), want);
    }

    #[test]
    fn live_screen_without_actions() {
        let screen = LiveScreen {
            header_bg: Color::PureBlack,
            header: None,
            body_bg: Color::PureBlack,
            left: None,
            right: None,
            content_bg: Color::PureBlack,
            content_icon: Some(Tinted {
                icon: Icon::ACTIVE_MUSIC,
                tint: Color::Green,
            }),
            line1: None,
            line2: None,
        };
        assert_eq!(
            screen.encode(0),
            [
                0x01, 0x00, 0x01, 0x00, 0x02, 0x01, 0x00, 0x00, 0x01, 94, 0x05, 0x00, 0x00
            ]
        );
    }

    #[test]
    fn menu_screen_layout() {
        let arrow = Some(Tinted {
            icon: Icon(3),
            tint: Color::Grey,
        });
        let screen = MenuScreen {
            header_bg: Color::PureBlack,
            header: None,
            body_bg: Color::PureBlack,
            up: arrow,
            down: None,
            left: None,
            right: None,
            content_icon: None,
            line1: t("A"),
            line2: None,
        };
        assert_eq!(
            screen.encode(1),
            [
                0x01, 0x01, 0x01, 0x00, 0x01, 0x01, 0x03, 0x11, 0x00, 0x00, 0x00, 0x00, 1, b'A',
                0x00, 0x00
            ]
        );
    }

    #[test]
    fn popup_layouts() {
        let bare = Popup {
            bg: Color::Grey,
            icon: None,
            text: t("Hi"),
            actions: None,
        };
        assert_eq!(
            bare.encode(2),
            [0x02, 0x02, 0x11, 0x00, 2, b'H', b'i', 0x00]
        );

        let left_only = Popup {
            actions: Some((action(Icon::LIVE_PLAY), None)),
            ..bare
        };
        assert_eq!(
            left_only.encode(2)[8..],
            [0x01, 0x11, 0x03, 0x00, 0x12, 0x00]
        );
    }

    #[test]
    fn small_commands() {
        assert_eq!(empty_popup(4), [0x02, 0x04, 0, 0, 0]);
        assert_eq!(
            active_indicators(5, indicator::MUSIC | indicator::PHONE),
            [0x03, 0x05, 0x00, 0x05]
        );
        assert_eq!(request_app_mode(6), [0x0a, 0x06]);
    }

    #[test]
    fn colours_read_back_by_id() {
        for (i, c) in Color::ALL.iter().enumerate() {
            assert_eq!(*c as usize, i);
            assert_eq!(Color::try_from(i as u8), Ok(*c));
        }
        assert!(Color::try_from(Color::ALL.len() as u8).is_err());
    }

    #[test]
    fn screen_ids_wrap() {
        let mut ids = ScreenIds { next: 255 };
        assert_eq!(ids.take(), 255);
        assert_eq!(ids.take(), 0);
    }
}
