//! Turn-by-turn guidance on the dash: the next manoeuvre's arrow and the distance to
//! it, end on the left, repeat on the right, and a confirmation before the
//! route ends. Without a route, the places a route can be started to from
//! the handlebar. Where the guidance and the places come from is a source's
//! business.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use roadsnitch_proto::screen::{Action, Color, Icon, LiveScreen, MenuScreen, Popup, Text, Tinted};

/// Which way a manoeuvre goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// The next thing the rider does, in the shapes the dash has icons for.
/// For roundabouts and U-turns, `Right` picks the unsuffixed icon and
/// `Left` its `_LEFT` mirror; which way each one is drawn on the dash has not
/// been looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Maneuver {
    Depart,
    Straight,
    Merge,
    Ferry,
    Turn(Side),
    SlightTurn(Side),
    SharpTurn(Side),
    UTurn(Side),
    Fork(Side),
    Ramp(Side),
    /// Into a roundabout. An exit the dash has a numbered icon for gets that
    /// icon, any other the plain roundabout.
    Roundabout {
        side: Side,
        exit: Option<u8>,
    },
    RoundaboutExit(Side),
    /// The destination, on that side of the road if known.
    Arrive(Option<Side>),
}

/// Highest roundabout exit with its own icon.
const NUMBERED_EXITS: u8 = 8;

impl Maneuver {
    /// The dash's icon for this manoeuvre.
    pub fn icon(self) -> Icon {
        let by_side = |side, left, right| match side {
            Side::Left => left,
            Side::Right => right,
        };
        match self {
            Maneuver::Depart => Icon::TURN_DEPART,
            Maneuver::Straight => Icon::TURN_STRAIGHT,
            Maneuver::Merge => Icon::TURN_MERGE,
            Maneuver::Ferry => Icon::TURN_FERRY,
            Maneuver::Turn(s) => by_side(s, Icon::TURN_LEFT, Icon::TURN_RIGHT),
            Maneuver::SlightTurn(s) => by_side(s, Icon::TURN_SLIGHT_LEFT, Icon::TURN_SLIGHT_RIGHT),
            Maneuver::SharpTurn(s) => by_side(s, Icon::TURN_SHARP_LEFT, Icon::TURN_SHARP_RIGHT),
            Maneuver::UTurn(s) => by_side(s, Icon::TURN_UTURN_LEFT, Icon::TURN_UTURN),
            Maneuver::Fork(s) => by_side(s, Icon::TURN_FORK_LEFT, Icon::TURN_FORK_RIGHT),
            Maneuver::Ramp(s) => by_side(s, Icon::TURN_RAMP_LEFT, Icon::TURN_RAMP_RIGHT),
            Maneuver::Roundabout {
                side,
                exit: Some(n @ 1..=NUMBERED_EXITS),
            } => {
                let first = by_side(side, Icon::TURN_ROUNDABOUT_1_LEFT, Icon::TURN_ROUNDABOUT_1);
                Icon(first.0 + n - 1)
            }
            Maneuver::Roundabout { side, .. } => {
                by_side(side, Icon::TURN_ROUNDABOUT_LEFT, Icon::TURN_ROUNDABOUT)
            }
            Maneuver::RoundaboutExit(s) => by_side(
                s,
                Icon::TURN_ROUNDABOUT_EXIT_LEFT,
                Icon::TURN_ROUNDABOUT_EXIT,
            ),
            Maneuver::Arrive(None) => Icon::TURN_ARRIVE,
            Maneuver::Arrive(Some(s)) => {
                by_side(s, Icon::TURN_ARRIVE_LEFT, Icon::TURN_ARRIVE_RIGHT)
            }
        }
    }
}

/// What is left of the whole route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Remaining {
    pub seconds: u32,
    pub metres: u32,
}

/// What a navigation source reports for the next manoeuvre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guidance {
    pub maneuver: Maneuver,
    /// Metres to the manoeuvre.
    pub distance_m: u32,
    /// The road the manoeuvre leads onto; empty if unknown.
    pub road: String,
    /// What is left to the destination, if the source knows.
    pub left: Option<Remaining>,
}

/// Below this many metres the distance is shown in metres.
const METRES_UP_TO: u32 = 1000;
/// Below this many metres, kilometres get one decimal.
const DECIMAL_KM_UP_TO: u32 = 10_000;
/// Metres are rounded to this step close to the turn, where it matters…
const NEAR_STEP: u32 = 10;
/// …and to this one further out, so the number does not churn.
const FAR_STEP: u32 = 50;
/// Where the coarser step starts.
const FAR_FROM: u32 = 300;

fn round_to(value: u32, step: u32) -> u32 {
    value.saturating_add(step / 2) / step * step
}

/// The distance as the dash shows it: "80 m", "450 m", "1.2 km", "14 km".
/// The rounding steps are our choice.
pub fn distance(metres: u32) -> String {
    let rounded = if metres < FAR_FROM {
        round_to(metres, NEAR_STEP)
    } else {
        round_to(metres, FAR_STEP)
    };
    if rounded < METRES_UP_TO {
        return format!("{rounded} m");
    }
    let tenths = round_to(metres, 100) / 100;
    if tenths * 100 < DECIMAL_KM_UP_TO {
        format!("{}.{} km", tenths / 10, tenths % 10)
    } else {
        format!("{} km", round_to(metres, 1000) / 1000)
    }
}

/// The time as the dash shows it: "1 min", "25 min", "1 h 05". Rounded to
/// the minute and never less than one, which is our choice.
pub fn duration(seconds: u32) -> String {
    let minutes = (seconds.saturating_add(30) / 60).max(1);
    if minutes < 60 {
        format!("{minutes} min")
    } else {
        format!("{} h {:02}", minutes / 60, minutes % 60)
    }
}

/// How far the manoeuvre is, or "Arrived" once the destination is reached:
/// "0 m" under the finish flag says less.
fn to_turn(guidance: &Guidance) -> String {
    match guidance {
        Guidance {
            maneuver: Maneuver::Arrive(_),
            distance_m: 0,
            ..
        } => "Arrived".into(),
        _ => distance(guidance.distance_m),
    }
}

/// Navigation colours.
pub(crate) const BASE: Color = Color::Green;
pub(crate) const LIGHT: Color = Color::GreenLight;
const DARK: Color = Color::GreenDark;

/// Header text when the road is unknown.
const NAVIGATING: &str = "Navigating";

pub(crate) fn white(text: &str) -> Option<Text<'_>> {
    Some(Text {
        text,
        color: Color::PureWhite,
    })
}

fn action(arrow: Icon, content: Icon) -> Option<Action> {
    Some(Action {
        icon: Tinted {
            icon: arrow,
            tint: Color::PureBlack,
        },
        content: Tinted {
            icon: content,
            tint: Color::PureWhite,
        },
        bg: LIGHT,
    })
}

fn live<'a>(
    header: &'a str,
    content: Icon,
    line1: Option<&'a str>,
    left: Icon,
    right: Icon,
) -> LiveScreen<'a> {
    LiveScreen {
        header_bg: BASE,
        header: white(header),
        body_bg: BASE,
        left: action(Icon::LIVE_ARROW_LEFT, left),
        right: action(Icon::LIVE_ARROW_RIGHT, right),
        content_bg: DARK,
        content_icon: Some(Tinted {
            icon: content,
            tint: Color::PureWhite,
        }),
        line1: line1.and_then(white),
        line2: None,
    }
}

/// The guidance screen: the manoeuvre's icon with the distance to it alone
/// under it, end on the left and the voice on the right: a speaker while
/// the directions are spoken, a cross while they are not. The header names the
/// road when the source knows it, with the time left in front, "25 min,
/// Main St": first, so that a long road loses its end to the line's limit
/// and not the time. One line under the icon is all the TFT draws: sent a
/// second, it kept the screen before (seen at the bike, build 94), as it
/// did for the menu screen of that shape (see `Pages::playlists_screen`).
/// Plain ASCII: whether the TFT's font has any other separator has not been
/// looked at.
pub fn screen(guidance: &Guidance, voice: bool, id: u8) -> Vec<u8> {
    let road = if guidance.road.is_empty() {
        NAVIGATING
    } else {
        &guidance.road
    };
    let header = match guidance.left {
        Some(left) => format!("{}, {road}", duration(left.seconds)),
        None => road.to_string(),
    };
    live(
        &header,
        guidance.maneuver.icon(),
        Some(&to_turn(guidance)),
        Icon::LIVE_CANCEL,
        if voice {
            Icon::LIVE_VOLUME_UP
        } else {
            Icon::LIVE_NEGATIVE
        },
    )
    .encode(id)
}

/// The bar that says what a press on the voice button did, since the
/// button's icon is small: "Voice on" or "Voice off" with the official
/// app's volume icons, shaped as the manoeuvre popup is. Not seen on the
/// TFT.
pub fn voice_popup(voice: bool, id: u8) -> Vec<u8> {
    let (icon, text) = if voice {
        (Icon::VOLUME, "Voice on")
    } else {
        (Icon::VOLUME_NONE, "Voice off")
    };
    Popup {
        bg: BASE,
        icon: Some(Tinted {
            icon,
            tint: Color::PureWhite,
        }),
        text: white(text),
        actions: None,
    }
    .encode(id)
}

/// The "End?" screen: no on the left, yes on the right.
pub fn confirm_end_screen(id: u8) -> Vec<u8> {
    live(
        "End?",
        Icon::CANCEL,
        None,
        Icon::LIVE_NEGATIVE,
        Icon::LIVE_ACCEPT,
    )
    .encode(id)
}

/// A manoeuvre this close shows as a popup on the app's other pages.
const POPUP_WITHIN_M: u32 = 500;

/// The bar across the bottom of another page when a manoeuvre is near: its
/// icon, the distance and the road, on green with no actions, as the
/// official app's manoeuvre popup is. `None` further out, and for going
/// straight on or setting off, which ask nothing of the rider. Popups have
/// not been seen on the TFT.
pub fn popup(guidance: &Guidance, id: u8) -> Option<Vec<u8>> {
    if guidance.distance_m > POPUP_WITHIN_M
        || matches!(guidance.maneuver, Maneuver::Straight | Maneuver::Depart)
    {
        return None;
    }
    let text = format!("{} {}", to_turn(guidance), guidance.road);
    Some(
        Popup {
            bg: BASE,
            icon: Some(Tinted {
                icon: guidance.maneuver.icon(),
                tint: Color::PureWhite,
            }),
            text: white(text.trim_end()),
            actions: None,
        }
        .encode(id),
    )
}

pub(crate) fn arrow(icon: Icon) -> Option<Tinted> {
    Some(Tinted {
        icon,
        tint: Color::PureBlack,
    })
}

/// What the navigation page says, while no route runs, about a route asked
/// for from the dash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// A route to the place of this name is being found.
    Finding(String),
    /// It could not be started: two lines saying why.
    Problem(String, String),
}

impl Notice {
    /// The notice's screen, with a left arrow back to the places. Each is
    /// one of the two shapes the TFT draws (see `Pages::playlists_screen`):
    /// the loading icon with the place's name, or two lines.
    pub fn screen(&self, id: u8) -> Vec<u8> {
        match self {
            Notice::Finding(place) => {
                words("Finding a route", Some(Icon::LOADING), place, None, id)
            }
            Notice::Problem(line1, line2) => words("Navigation", None, line1, Some(line2), id),
        }
    }
}

/// A menu screen of words alone, with a left arrow back.
fn words(header: &str, icon: Option<Icon>, line1: &str, line2: Option<&str>, id: u8) -> Vec<u8> {
    MenuScreen {
        header_bg: BASE,
        header: white(header),
        body_bg: LIGHT,
        up: None,
        down: None,
        left: arrow(Icon::MENU_ARROW_LEFT),
        right: None,
        content_icon: icon.map(|icon| Tinted {
            icon,
            tint: Color::PureWhite,
        }),
        line1: white(line1),
        line2: line2.and_then(white),
    }
    .encode(id)
}

/// Shown when no route is running and there is no place to start one to.
pub fn idle_screen(id: u8) -> Vec<u8> {
    words(
        "Navigation",
        None,
        "No route",
        Some("Start one on the phone"),
        id,
    )
}

/// What a press asks of the navigation source while a route runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    VolumeUp,
    VolumeDown,
    /// Turn the spoken directions off, or back on.
    ToggleVoice,
    /// Stop the route; only after the rider confirmed it.
    End,
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn distances_round_by_range() {
        let cases = [
            (0, "0 m"),
            (84, "80 m"),
            (85, "90 m"),
            (299, "300 m"),
            (310, "300 m"),
            (326, "350 m"),
            (974, "950 m"),
            (975, "1.0 km"),
            (1234, "1.2 km"),
            (9_949, "9.9 km"),
            (9_950, "10 km"),
            (10_000, "10 km"),
            (14_499, "14 km"),
            (u32::MAX, "4294967 km"),
        ];
        for (metres, shown) in cases {
            assert_eq!(distance(metres), shown, "{metres} m");
        }
    }

    #[test]
    fn maneuver_icons() {
        assert_eq!(Maneuver::Turn(Side::Left).icon(), Icon(53));
        assert_eq!(Maneuver::Turn(Side::Right).icon(), Icon(44));
        assert_eq!(Maneuver::UTurn(Side::Right).icon(), Icon(47));
        assert_eq!(Maneuver::Arrive(None).icon(), Icon(40));
        assert_eq!(Maneuver::Arrive(Some(Side::Left)).icon(), Icon(61));
        let roundabout = |side, exit| Maneuver::Roundabout { side, exit }.icon();
        assert_eq!(roundabout(Side::Right, Some(1)), Icon(62));
        assert_eq!(roundabout(Side::Right, Some(8)), Icon(69));
        assert_eq!(roundabout(Side::Left, Some(1)), Icon(70));
        assert_eq!(roundabout(Side::Left, Some(8)), Icon(77));
        assert_eq!(roundabout(Side::Right, Some(9)), Icon(49));
        assert_eq!(roundabout(Side::Right, Some(0)), Icon(49));
        assert_eq!(roundabout(Side::Left, None), Icon(58));
    }

    #[test]
    fn guidance_screen_bytes() {
        let guidance = Guidance {
            maneuver: Maneuver::Turn(Side::Left),
            distance_m: 120,
            road: "Main St".into(),
            left: None,
        };
        // Header green with the road in white, live body type, body green;
        // left: black arrow, white cancel, green-light; right: black arrow,
        // white volume-up (the voice is on), green-light; content green-dark with a white turn-left
        // icon, "120 m" in white, no second line.
        let mut expected = vec![0x01, 0x04, 0x05, 7];
        expected.extend_from_slice(b"Main St");
        expected.extend_from_slice(&[0x00, 0x02, 0x05]);
        expected.extend_from_slice(&[0x01, 0x01, 0x01, 0x00, 0x04]);
        expected.extend_from_slice(&[0x02, 0x01, 11, 0x00, 0x04]);
        expected.extend_from_slice(&[0x06, 53, 0x00, 5]);
        expected.extend_from_slice(b"120 m");
        expected.extend_from_slice(&[0x00, 0x00]);
        assert_eq!(screen(&guidance, true, 4), expected);
    }

    #[test]
    fn unknown_road_says_navigating() {
        let guidance = Guidance {
            maneuver: Maneuver::Straight,
            distance_m: 2000,
            road: String::new(),
            left: None,
        };
        let bytes = screen(&guidance, true, 0);
        assert_eq!(&bytes[4..4 + NAVIGATING.len()], NAVIGATING.as_bytes());
    }

    #[test]
    fn durations_round_to_the_minute() {
        let cases = [
            (0, "1 min"),
            (89, "1 min"),
            (90, "2 min"),
            (59 * 60 + 29, "59 min"),
            (59 * 60 + 30, "1 h 00"),
            (65 * 60, "1 h 05"),
            (10 * 3600 + 30 * 60, "10 h 30"),
            (u32::MAX, "1193046 h 28"),
        ];
        for (seconds, shown) in cases {
            assert_eq!(duration(seconds), shown, "{seconds} s");
        }
    }

    fn turn(distance_m: u32, left: Option<Remaining>) -> Guidance {
        Guidance {
            maneuver: Maneuver::Turn(Side::Left),
            distance_m,
            road: "Main St".into(),
            left,
        }
    }

    #[test]
    fn the_distance_has_its_row_and_the_time_left_leads_the_header() {
        let left = Some(Remaining {
            seconds: 25 * 60,
            metres: 11_000,
        });
        let bytes = screen(&turn(350, left), true, 0);
        assert_eq!(&bytes[3..19], b"\x0f25 min, Main St");
        // The distance, white, and no second line: the TFT draws none.
        assert!(bytes.ends_with(b"\x05350 m\x00\x00"));
        // Nothing known of what is left: the road alone.
        let bytes = screen(&turn(350, None), true, 0);
        assert_eq!(&bytes[3..11], b"\x07Main St");
        assert!(bytes.ends_with(b"\x05350 m\x00\x00"));
    }

    #[test]
    fn the_right_button_shows_whether_the_voice_is_on() {
        let on = screen(&turn(350, None), true, 0);
        let off = screen(&turn(350, None), false, 0);
        let differing: Vec<_> = on.iter().zip(&off).filter(|(a, b)| a != b).collect();
        assert_eq!(on.len(), off.len());
        assert_eq!(differing, [(&11, &15)], "the right action's icon alone");
        let mut said = vec![0x02, 9, 0x05, 118, 0x00, 9];
        said.extend_from_slice(b"Voice off");
        said.push(0x00);
        assert_eq!(voice_popup(false, 9), said);
        assert_eq!(voice_popup(true, 9)[3], 117);
    }

    #[test]
    fn reaching_the_destination_says_so() {
        let arrive = |distance_m| Guidance {
            maneuver: Maneuver::Arrive(None),
            distance_m,
            road: String::new(),
            left: None,
        };
        assert_eq!(to_turn(&arrive(0)), "Arrived");
        assert_eq!(to_turn(&arrive(40)), "40 m", "not there yet");
        assert_eq!(to_turn(&turn(0, None)), "0 m", "only at the destination");
        let mut expected = vec![0x02, 9, 0x05, 40, 0x00, 7];
        expected.extend_from_slice(b"Arrived");
        expected.push(0x00);
        assert_eq!(popup(&arrive(0), 9), Some(expected));
    }

    #[test]
    fn popup_only_for_a_near_manoeuvre_that_asks_something() {
        assert_eq!(popup(&turn(POPUP_WITHIN_M + 1, None), 0), None);
        let straight = Guidance {
            maneuver: Maneuver::Straight,
            ..turn(100, None)
        };
        assert_eq!(popup(&straight, 0), None);
        // Popup, id, green, the white turn-left icon, the text in white,
        // no actions.
        let mut expected = vec![0x02, 9, 0x05, 53, 0x00, 13];
        expected.extend_from_slice(b"120 m Main St");
        expected.push(0x00);
        assert_eq!(popup(&turn(120, None), 9), Some(expected));
        // No road: the distance alone, without the space after it.
        let unnamed = Guidance {
            road: String::new(),
            ..turn(120, None)
        };
        let mut expected = vec![0x02, 9, 0x05, 53, 0x00, 5];
        expected.extend_from_slice(b"120 m");
        expected.push(0x00);
        assert_eq!(popup(&unnamed, 9), Some(expected));
    }

    #[test]
    fn notice_screen_bytes() {
        // Header green, the status in white, menu body, body green-light;
        // only a left arrow; the white loading icon and the place's name.
        let mut expected = vec![0x01, 3, 0x05, 15];
        expected.extend_from_slice(b"Finding a route");
        expected.extend_from_slice(&[0x00, 0x01, 0x04, 0x00, 0x00, 0x01, 0x01, 0x00]);
        expected.extend_from_slice(&[89, 0x00, 4]);
        expected.extend_from_slice(b"Home");
        expected.extend_from_slice(&[0x00, 0x00]);
        assert_eq!(Notice::Finding("Home".into()).screen(3), expected);
        // A problem: no icon, two lines.
        let mut expected = vec![0x01, 3, 0x05, 10];
        expected.extend_from_slice(b"Navigation");
        expected.extend_from_slice(&[0x00, 0x01, 0x04, 0x00, 0x00, 0x01, 0x01, 0x00]);
        expected.extend_from_slice(&[0x00, 8]);
        expected.extend_from_slice(b"No route");
        expected.extend_from_slice(&[0x00, 4]);
        expected.extend_from_slice(b"Home");
        expected.push(0x00);
        assert_eq!(
            Notice::Problem("No route".into(), "Home".into()).screen(3),
            expected
        );
    }
}
