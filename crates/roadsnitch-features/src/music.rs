//! The music feature: its live screen, the writes that
//! put it up, and what each handlebar press means while it shows.

use alloc::string::String;
use alloc::vec::Vec;

use roadsnitch_proto::inbound::Function;
use roadsnitch_proto::screen::{
    self, Action as ScreenAction, Color, Icon, LiveScreen, ScreenIds, Text, Tinted, capability,
    indicator,
};

/// What a music source reports, whichever player it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

/// Music colours: header and body in
/// the base colour, action buttons in the light one, content in the dark one.
const BASE: Color = Color::Orange;
const LIGHT: Color = Color::OrangeLight;
const DARK: Color = Color::OrangeDark;

/// A button: black arrow glyph, white icon inside, on the light colour.
fn action(arrow: Icon, content: Icon) -> ScreenAction {
    ScreenAction {
        icon: Tinted {
            icon: arrow,
            tint: Color::PureBlack,
        },
        content: Tinted {
            icon: content,
            tint: Color::PureWhite,
        },
        bg: LIGHT,
    }
}

/// Header = player name, line 1 = title, line 2 = artist, left = previous
/// (drawn as the retry glyph: no previous-track icon is known), right =
/// next. Play and pause have no button on the screen: they are a long press
/// (see [`press`]).
pub fn screen(track: &Track) -> LiveScreen<'_> {
    let white = |text| {
        Some(Text {
            text,
            color: Color::PureWhite,
        })
    };
    LiveScreen {
        header_bg: BASE,
        header: white(&track.app),
        body_bg: BASE,
        left: Some(action(Icon::LIVE_ARROW_LEFT, Icon::LIVE_RETRY)),
        right: Some(action(Icon::LIVE_ARROW_RIGHT, Icon::LIVE_NEXT)),
        content_bg: DARK,
        content_icon: None,
        line1: white(&track.title),
        line2: white(&track.artist),
    }
}

/// The screen commands that put the music screen up on a dash with the given
/// display-capability byte: see [`setup_writes_with`].
pub fn setup_writes(
    ids: &mut ScreenIds,
    track: &Track,
    display_capability: u8,
    switch: bool,
) -> Vec<Vec<u8>> {
    setup_writes_with(ids, display_capability, switch, |id| {
        screen(track).encode(id)
    })
}

/// The music indicator and an empty popup where the dash supports them, the
/// screen `encode` makes from its request ID, and optionally a request to
/// switch the dash to the app's screen.
pub fn setup_writes_with(
    ids: &mut ScreenIds,
    display_capability: u8,
    switch: bool,
    encode: impl FnOnce(u8) -> Vec<u8>,
) -> Vec<Vec<u8>> {
    let mut writes = Vec::new();
    if display_capability & capability::INDICATOR != 0 {
        writes.push(screen::active_indicators(ids.take(), indicator::MUSIC));
    }
    if display_capability & capability::POPUP != 0 {
        writes.push(screen::empty_popup(ids.take()));
    }
    writes.push(encode(ids.take()));
    if switch {
        writes.push(screen::request_app_mode(ids.take()));
    }
    writes
}

/// What a press does on the music page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    VolumeUp,
    VolumeDown,
    /// The screen's left button: back to the start of the track, or to
    /// the track before from there.
    PreviousTrack,
    /// The screen's right button.
    NextTrack,
    TogglePlayPause,
    /// Leaves the music page for the list it was picked from.
    Menu,
}

/// The press mapping. Play and pause are the long press down, which the
/// official app's tutorial calls mute (the rider's layout, 2026-12-20).
pub fn press(function: Function) -> Option<Press> {
    Some(match function {
        Function::Previous => Press::VolumeUp,
        Function::Next => Press::VolumeDown,
        Function::VolumeMute => Press::TogglePlayPause,
        Function::Back => Press::PreviousTrack,
        Function::Select => Press::NextTrack,
        Function::Menu => Press::Menu,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Track {
        Track {
            app: "Spotify".into(),
            title: "roadsnitch test".into(),
            artist: "press a button".into(),
            playing: true,
        }
    }

    fn hex(bytes: &[u8]) -> String {
        use core::fmt::Write;
        let mut s = String::new();
        for b in bytes {
            write!(s, "{b:02x}").unwrap();
        }
        s
    }

    #[test]
    fn setup_matches_the_linux_tool_frames() {
        // `roadsnitch-linux frames` output before this code moved here, but
        // for the left button's content: retry (06) where pause (04) was.
        let all = capability::INDICATOR | capability::POPUP | capability::SCREEN;
        let writes = setup_writes(&mut ScreenIds::new(), &track(), all, true);
        let writes: Vec<String> = writes.iter().map(|w| hex(w)).collect();
        assert_eq!(
            writes,
            [
                "03000004",
                "0201000000",
                "01020e0753706f7469667900020e010106000d020105000d0f000f726f6164736e697463682074657374000e7072657373206120627574746f6e00",
                "0a03",
            ]
        );
    }

    #[test]
    fn setup_skips_what_the_dash_lacks() {
        let writes = setup_writes(&mut ScreenIds::new(), &track(), capability::SCREEN, false);
        assert_eq!(writes.len(), 1);
        // The screen takes the first request ID when nothing precedes it.
        assert_eq!(writes[0][..2], [0x01, 0x00]);
    }

    #[test]
    fn presses_map_to_actions() {
        assert_eq!(press(Function::Back), Some(Press::PreviousTrack));
        assert_eq!(press(Function::VolumeMute), Some(Press::TogglePlayPause));
        assert_eq!(press(Function::Select), Some(Press::NextTrack));
        assert_eq!(press(Function::Previous), Some(Press::VolumeUp));
        assert_eq!(press(Function::Next), Some(Press::VolumeDown));
        assert_eq!(press(Function::ModeApp), None);
    }
}
