//! The simulator's state as JSON for the browser page.

use std::fmt::Write;

use roadsnitch_proto::screen::decode::{self, Command};
use roadsnitch_proto::screen::{Action, Color, Icon, Text, Tinted, indicator};

use super::state::Dash;

/// Drawn for a colour the app never registered, so it stands out.
const UNREGISTERED: [u8; 3] = [0xff, 0x00, 0xff];

/// A JSON string literal (RFC 8259, section 7): quote, backslash and the
/// control characters escaped, everything else as is.
fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Where an icon ID appears decides what it means: the sets overlap.
#[derive(Clone, Copy)]
enum Place {
    LiveGlyph,
    ActionContent,
    MenuArrow,
    Content,
}

fn icon_name(place: Place, icon: Icon) -> String {
    let known = match place {
        Place::LiveGlyph => match icon {
            Icon::LIVE_ARROW_LEFT => Some("arrow-left"),
            Icon::LIVE_ARROW_RIGHT => Some("arrow-right"),
            _ => None,
        },
        Place::ActionContent => match icon {
            Icon::LIVE_PLAY => Some("play"),
            Icon::LIVE_PAUSE => Some("pause"),
            Icon::LIVE_NEXT => Some("next"),
            Icon::LIVE_CANCEL => Some("cancel"),
            Icon::LIVE_RETRY => Some("retry"),
            Icon::LIVE_ACCEPT => Some("accept"),
            Icon::LIVE_NEGATIVE => Some("negative"),
            Icon::LIVE_VOLUME_UP => Some("volume-up"),
            _ => None,
        },
        Place::MenuArrow => match icon {
            Icon::MENU_ARROW_LEFT => Some("arrow-left"),
            Icon::MENU_ARROW_RIGHT => Some("arrow-right"),
            Icon::MENU_ARROW_UP => Some("arrow-up"),
            Icon::MENU_ARROW_DOWN => Some("arrow-down"),
            _ => None,
        },
        Place::Content => match icon {
            Icon::NAVIGATION => Some("navigation"),
            Icon::MUSIC => Some("music"),
            Icon::ACTIVE_MUSIC => Some("active-music"),
            Icon::MUSIC_PLAYER => Some("music-player"),
            Icon::ACTIVE_NAVIGATION => Some("active-navigation"),
            Icon::CANCEL => Some("cancel"),
            Icon::NAVIGATION_ENDED => Some("navigation-ended"),
            Icon::SEARCH => Some("search"),
            Icon::LOADING => Some("loading"),
            Icon::FAVORITE_PLACE => Some("favorite-place"),
            Icon::VOLUME => Some("volume"),
            Icon::VOLUME_NONE => Some("volume-none"),
            Icon::WEATHER_SUNNY => Some("weather-sunny"),
            Icon::WEATHER_CLEAR => Some("weather-clear"),
            Icon::WEATHER_SUN_AND_CLOUD => Some("weather-sun-and-cloud"),
            Icon::WEATHER_CLOUDY => Some("weather-cloudy"),
            Icon::WEATHER_RAIN => Some("weather-rain"),
            Icon::WEATHER_STORM => Some("weather-storm"),
            Icon::WEATHER_SNOW => Some("weather-snow"),
            Icon::WEATHER_FOG => Some("weather-fog"),
            Icon::FORECAST => Some("forecast"),
            Icon::NO_WEATHER => Some("no-weather"),
            _ => turn_name(icon),
        },
    };
    if let Some(name) = known {
        return name.to_string();
    }
    if let Place::Content = place
        && let Some(name) = numbered_exit(icon)
    {
        return name;
    }
    format!("icon {}", icon.0)
}

fn turn_name(icon: Icon) -> Option<&'static str> {
    Some(match icon {
        Icon::TURN_STRAIGHT => "straight",
        Icon::TURN_ARRIVE => "arrive",
        Icon::TURN_ARRIVE_LEFT => "arrive-left",
        Icon::TURN_ARRIVE_RIGHT => "arrive-right",
        Icon::TURN_DEPART => "depart",
        Icon::TURN_MERGE => "merge",
        Icon::TURN_FERRY => "ferry",
        Icon::TURN_LEFT => "turn-left",
        Icon::TURN_RIGHT => "turn-right",
        Icon::TURN_SLIGHT_LEFT => "slight-left",
        Icon::TURN_SLIGHT_RIGHT => "slight-right",
        Icon::TURN_SHARP_LEFT => "sharp-left",
        Icon::TURN_SHARP_RIGHT => "sharp-right",
        Icon::TURN_UTURN_LEFT => "uturn-left",
        Icon::TURN_UTURN => "uturn",
        Icon::TURN_FORK_LEFT => "fork-left",
        Icon::TURN_FORK_RIGHT => "fork-right",
        Icon::TURN_RAMP_LEFT => "ramp-left",
        Icon::TURN_RAMP_RIGHT => "ramp-right",
        Icon::TURN_ROUNDABOUT_LEFT => "roundabout-left",
        Icon::TURN_ROUNDABOUT => "roundabout",
        Icon::TURN_ROUNDABOUT_EXIT_LEFT => "roundabout-exit-left",
        Icon::TURN_ROUNDABOUT_EXIT => "roundabout-exit",
        _ => return None,
    })
}

/// Exits on the dash: the numbered roundabout icons, eight per side.
const EXITS: u8 = 8;

/// "roundabout-2" or "roundabout-left-2" for a numbered exit.
fn numbered_exit(icon: Icon) -> Option<String> {
    let (first, side) = if icon.0 >= Icon::TURN_ROUNDABOUT_1_LEFT.0 {
        (Icon::TURN_ROUNDABOUT_1_LEFT.0, "roundabout-left")
    } else {
        (Icon::TURN_ROUNDABOUT_1.0, "roundabout")
    };
    let n = icon.0.checked_sub(first)? + 1;
    (n <= EXITS).then(|| format!("{side}-{n}"))
}

struct View<'a> {
    dash: &'a Dash,
}

impl View<'_> {
    fn color(&self, c: Color) -> String {
        let [r, g, b] = match c {
            Color::PureWhite => [0xff; 3],
            Color::PureBlack => [0x00; 3],
            c => self.dash.color(c).unwrap_or(UNREGISTERED),
        };
        quote(&format!("#{r:02x}{g:02x}{b:02x}"))
    }

    fn text(&self, t: Option<Text<'_>>) -> String {
        t.map_or("null".into(), |t| {
            format!(
                r#"{{"text":{},"color":{}}}"#,
                quote(t.text),
                self.color(t.color)
            )
        })
    }

    fn icon(&self, place: Place, t: Option<Tinted>) -> String {
        t.map_or("null".into(), |t| {
            format!(
                r#"{{"name":{},"tint":{}}}"#,
                quote(&icon_name(place, t.icon)),
                self.color(t.tint)
            )
        })
    }

    fn action(&self, a: Option<Action>) -> String {
        a.map_or("null".into(), |a| {
            format!(
                r#"{{"glyph":{},"content":{},"bg":{}}}"#,
                self.icon(Place::LiveGlyph, Some(a.icon)),
                self.icon(Place::ActionContent, Some(a.content)),
                self.color(a.bg)
            )
        })
    }

    fn screen(&self, bytes: &[u8]) -> String {
        let Ok(d) = decode::decode(bytes) else {
            return "null".into();
        };
        match d.body {
            Command::Live(s) => format!(
                r#"{{"kind":"live","headerBg":{},"header":{},"bodyBg":{},"left":{},"right":{},"contentBg":{},"contentIcon":{},"line1":{},"line2":{}}}"#,
                self.color(s.header_bg),
                self.text(s.header),
                self.color(s.body_bg),
                self.action(s.left),
                self.action(s.right),
                self.color(s.content_bg),
                self.icon(Place::Content, s.content_icon),
                self.text(s.line1),
                self.text(s.line2),
            ),
            Command::Menu(s) => format!(
                r#"{{"kind":"menu","headerBg":{},"header":{},"bodyBg":{},"up":{},"down":{},"left":{},"right":{},"contentIcon":{},"line1":{},"line2":{}}}"#,
                self.color(s.header_bg),
                self.text(s.header),
                self.color(s.body_bg),
                self.icon(Place::MenuArrow, s.up),
                self.icon(Place::MenuArrow, s.down),
                self.icon(Place::MenuArrow, s.left),
                self.icon(Place::MenuArrow, s.right),
                self.icon(Place::Content, s.content_icon),
                self.text(s.line1),
                self.text(s.line2),
            ),
            Command::Popup(p) => format!(
                r#"{{"kind":"popup","bg":{},"icon":{},"text":{}}}"#,
                self.color(p.bg),
                self.icon(Place::Content, p.icon),
                self.text(p.text),
            ),
            Command::Indicators(_) | Command::RequestAppMode => "null".into(),
        }
    }
}

const INDICATORS: [(u8, &str); 6] = [
    (indicator::PHONE, "phone"),
    (indicator::NAVIGATION, "navigation"),
    (indicator::MUSIC, "music"),
    (indicator::MESSAGE, "message"),
    (indicator::MUTE, "mute"),
    (indicator::NO_NETWORK, "no network"),
];

/// The page's whole state.
pub fn json(dash: &Dash, connected: bool) -> String {
    let v = View { dash };
    let indicators: Vec<String> = INDICATORS
        .iter()
        .filter(|(bit, _)| dash.indicators & bit != 0)
        .map(|(_, name)| quote(name))
        .collect();
    let log: Vec<String> = dash.log.iter().map(|l| quote(l)).collect();
    format!(
        r#"{{"version":{},"connected":{},"paired":{},"showingApp":{},"indicators":[{}],"screen":{},"popup":{},"log":[{}]}}"#,
        dash.version,
        connected,
        dash.paired(),
        dash.showing_app,
        indicators.join(","),
        dash.screen
            .as_deref()
            .map_or("null".into(), |s| v.screen(s)),
        dash.popup.as_deref().map_or("null".into(), |s| v.screen(s)),
        log.join(","),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use roadsnitch_features::music::{self, Track};
    use roadsnitch_proto::assignment;

    #[test]
    fn quotes_per_rfc_8259() {
        assert_eq!(quote("plain"), r#""plain""#);
        assert_eq!(quote(r#"a"b\c"#), r#""a\"b\\c""#);
        assert_eq!(quote("tab\there\n"), r#""tab\u0009here\u000a""#);
        assert_eq!(quote("\u{1f}\u{20}"), "\"\\u001f \"");
        assert_eq!(quote("ある曲 ♪"), "\"ある曲 ♪\"");
    }

    #[test]
    fn music_screen_shows_with_registered_colours() {
        let mut d = Dash::new(None);
        for w in assignment::setup_writes(true) {
            d.assignment_write(&w);
        }
        let track = Track {
            app: "Spotify".into(),
            title: "Say \"hi\"".into(),
            artist: "Band".into(),
            playing: true,
        };
        d.screen_write(&music::screen(&track).encode(1));
        let json = json(&d, true);
        assert!(json.contains(r#""kind":"live""#), "{json}");
        assert!(json.contains(r#""text":"Say \"hi\"""#), "{json}");
        assert!(json.contains(r#""name":"retry""#), "{json}");
        let unregistered = quote("#ff00ff");
        assert!(
            !json.contains(&unregistered),
            "every colour registered: {json}"
        );
    }

    #[test]
    fn unregistered_colours_stand_out() {
        let mut d = Dash::new(None);
        let track = Track {
            app: "A".into(),
            title: "T".into(),
            artist: "B".into(),
            playing: false,
        };
        d.screen_write(&music::screen(&track).encode(1));
        assert!(json(&d, false).contains("#ff00ff"));
    }

    #[test]
    fn turn_icons_are_named_as_content_only() {
        assert_eq!(icon_name(Place::Content, Icon::TURN_LEFT), "turn-left");
        assert_eq!(icon_name(Place::Content, Icon(62)), "roundabout-1");
        assert_eq!(icon_name(Place::Content, Icon(69)), "roundabout-8");
        assert_eq!(icon_name(Place::Content, Icon(70)), "roundabout-left-1");
        assert_eq!(icon_name(Place::Content, Icon(77)), "roundabout-left-8");
        assert_eq!(icon_name(Place::Content, Icon(78)), "ferry");
        assert_eq!(icon_name(Place::Content, Icon(79)), "icon 79");
        assert_eq!(icon_name(Place::Content, Icon(96)), "favorite-place");
        assert_eq!(icon_name(Place::Content, Icon(6)), "search");
        assert_eq!(icon_name(Place::Content, Icon(89)), "loading");
        assert_eq!(icon_name(Place::Content, Icon(14)), "weather-rain");
        assert_eq!(icon_name(Place::Content, Icon(90)), "forecast");
        assert_eq!(icon_name(Place::Content, Icon(61)), "arrive-left");
        assert_eq!(icon_name(Place::ActionContent, Icon(53)), "icon 53");
    }

    #[test]
    fn guidance_screen_shows() {
        use roadsnitch_features::navigation::{self, Guidance, Maneuver, Side};
        let mut d = Dash::new(None);
        let guidance = Guidance {
            maneuver: Maneuver::Roundabout {
                side: Side::Right,
                exit: Some(2),
            },
            distance_m: 450,
            road: "Ring Road".into(),
            left: None,
        };
        d.screen_write(&navigation::screen(&guidance, true, 1));
        let json = json(&d, true);
        assert!(json.contains(r#""name":"roundabout-2""#), "{json}");
        assert!(json.contains(r#""text":"450 m""#), "{json}");
        assert!(json.contains(r#""name":"volume-up""#), "{json}");
    }
}
