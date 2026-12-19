//! Turn-by-turn guidance on the dash: the next manoeuvre's arrow and the distance to
//! it, end on the left, repeat on the right, and a confirmation before the
//! route ends. Where the guidance comes from is a source's business.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use roadsnitch_proto::screen::{Action, Color, Icon, LiveScreen, MenuScreen, Text, Tinted};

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

/// What a navigation source reports for the next manoeuvre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guidance {
    pub maneuver: Maneuver,
    /// Metres to the manoeuvre.
    pub distance_m: u32,
    /// The road the manoeuvre leads onto; empty if unknown.
    pub road: String,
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
    (value + step / 2) / step * step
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

/// Navigation colours.
const BASE: Color = Color::Green;
const LIGHT: Color = Color::GreenLight;
const DARK: Color = Color::GreenDark;

/// Header text when the road is unknown.
const NAVIGATING: &str = "Navigating";

fn white(text: &str) -> Option<Text<'_>> {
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

/// The guidance screen: the manoeuvre's icon with the distance under it,
/// end on the left and repeat on the right. The header names the road when
/// the source knows it.
pub fn screen(guidance: &Guidance, id: u8) -> Vec<u8> {
    let header = if guidance.road.is_empty() {
        NAVIGATING
    } else {
        &guidance.road
    };
    let distance = distance(guidance.distance_m);
    live(
        header,
        guidance.maneuver.icon(),
        Some(&distance),
        Icon::LIVE_CANCEL,
        Icon::LIVE_RETRY,
    )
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

/// Shown when no route is running, with a left arrow back to the menu.
pub fn idle_screen(id: u8) -> Vec<u8> {
    let arrow = |icon| {
        Some(Tinted {
            icon,
            tint: Color::PureBlack,
        })
    };
    MenuScreen {
        header_bg: BASE,
        header: white("Navigation"),
        body_bg: LIGHT,
        up: None,
        down: None,
        left: arrow(Icon::MENU_ARROW_LEFT),
        right: None,
        content_icon: Some(Tinted {
            icon: Icon::NAVIGATION,
            tint: Color::PureWhite,
        }),
        line1: white("No route"),
        line2: white("Start one on the phone"),
    }
    .encode(id)
}

/// What a press asks of the navigation source while a route runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    VolumeUp,
    VolumeDown,
    /// Say the next manoeuvre again.
    Repeat,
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
        };
        // Header green with the road in white, live body type, body green;
        // left: black arrow, white cancel, green-light; right: black arrow,
        // white retry, green-light; content green-dark with a white turn-left
        // icon, "120 m" in white, no second line.
        let mut expected = vec![0x01, 0x04, 0x05, 7];
        expected.extend_from_slice(b"Main St");
        expected.extend_from_slice(&[0x00, 0x02, 0x05]);
        expected.extend_from_slice(&[0x01, 0x01, 0x01, 0x00, 0x04]);
        expected.extend_from_slice(&[0x02, 0x01, 0x06, 0x00, 0x04]);
        expected.extend_from_slice(&[0x06, 53, 0x00, 5]);
        expected.extend_from_slice(b"120 m");
        expected.extend_from_slice(&[0x00, 0x00]);
        assert_eq!(screen(&guidance, 4), expected);
    }

    #[test]
    fn unknown_road_says_navigating() {
        let guidance = Guidance {
            maneuver: Maneuver::Straight,
            distance_m: 2000,
            road: String::new(),
        };
        let bytes = screen(&guidance, 0);
        assert_eq!(&bytes[4..4 + NAVIGATING.len()], NAVIGATING.as_bytes());
    }
}
