//! What the simulator holds and how it answers, with no Bluetooth or HTTP:
//! the GATT callbacks and the browser page both go through [`Dash`].

use std::collections::VecDeque;

use roadsnitch_proto::dash;
use roadsnitch_proto::inbound::Function;
use roadsnitch_proto::screen::Color;
use roadsnitch_proto::screen::decode::{self, Command};
use roadsnitch_proto::security::SessionKey;

use crate::hex;

/// Lines of traffic the page shows.
const LOG_LINES: usize = 200;

/// A handlebar press as the rider makes it. The dash turns these into
/// functions itself; which gesture does what is a best guess, not from
/// watching the bike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Up,
    Down,
    Left,
    Right,
    LongLeft,
    LongRight,
    LongDown,
}

impl Button {
    pub fn parse(name: &str) -> Option<Button> {
        Some(match name {
            "up" => Button::Up,
            "down" => Button::Down,
            "left" => Button::Left,
            "right" => Button::Right,
            "long-left" => Button::LongLeft,
            "long-right" => Button::LongRight,
            "long-down" => Button::LongDown,
            _ => return None,
        })
    }
}

/// The simulated TFT's state for one run.
pub struct Dash {
    key: Option<SessionKey>,
    /// What a DataSource read returns: the last security reply.
    data_source: Vec<u8>,
    increment: u32,
    /// RGB per colour slot, as the app registered them.
    colors: [Option<[u8; 3]>; Color::ALL.len()],
    /// The dash shows the app's screens, not its own.
    pub showing_app: bool,
    /// The last full screen, live or menu.
    pub screen: Option<Vec<u8>>,
    /// The last popup; an empty one clears it on the bike, presumably.
    pub popup: Option<Vec<u8>>,
    pub indicators: u8,
    pub log: VecDeque<String>,
    /// Bumped on every change, so the page can tell it is stale.
    pub version: u64,
}

impl Dash {
    pub fn new(key: Option<SessionKey>) -> Self {
        Self {
            key,
            data_source: Vec::new(),
            increment: 1,
            colors: [None; Color::ALL.len()],
            showing_app: false,
            screen: None,
            popup: None,
            indicators: 0,
            log: VecDeque::new(),
            version: 0,
        }
    }

    pub fn note(&mut self, line: impl Into<String>) {
        let line = line.into();
        println!("{line}");
        if self.log.len() == LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back(line);
        self.version += 1;
    }

    pub fn paired(&self) -> bool {
        self.key.is_some()
    }

    pub fn color(&self, c: Color) -> Option<[u8; 3]> {
        self.colors[c as usize]
    }

    pub fn security_status(&mut self) -> Vec<u8> {
        let status = dash::security_status(self.paired());
        self.note(format!("← security status {}", hex(&status)));
        status.to_vec()
    }

    /// A write to the Security ControlPoint. Returns the new key when a
    /// key exchange issued one, for the caller to keep.
    pub fn security_write(&mut self, write: &[u8]) -> Option<SessionKey> {
        self.note(format!("→ security {}", hex(write)));
        if self.key.is_none() {
            match dash::key_exchange_reply(&mut rand::rng(), write) {
                Ok((key, reply)) => {
                    self.note("paired: issued a session key");
                    self.data_source = reply;
                    self.key = Some(key.clone());
                    return Some(key);
                }
                Err(e) => self.note(format!("refusing: {e}")),
            }
            self.data_source = vec![dash::REJECTED];
            return None;
        }
        // One key slot: with a key held, only validation is answered.
        let key = self.key.clone()?;
        self.data_source = dash::validation_reply(&key, write, self.increment);
        if self.data_source == [dash::REJECTED] {
            self.note("validation failed: not the key this dash issued");
        } else {
            self.note("validated");
        }
        None
    }

    /// A DataSource read from `offset`: a long reply is read in pieces.
    pub fn data_source(&mut self, offset: usize) -> Option<Vec<u8>> {
        let rest = self.data_source.get(offset..)?.to_vec();
        if offset == 0 {
            self.note(format!("← security reply ({} bytes)", rest.len()));
        }
        Some(rest)
    }

    /// A write to AssignmentControl; returns the result to notify, if any.
    /// After the end of assignments the bike shows its own screen and says
    /// so with MODE_HU, returned as the second value.
    pub fn assignment_write(&mut self, write: &[u8]) -> (Option<Vec<u8>>, Option<Function>) {
        self.note(format!("→ assignment {}", hex(write)));
        if let Some((c, rgb)) = dash::color_registration(write) {
            self.colors[c as usize] = Some(rgb);
        }
        let result = dash::assignment_result(write);
        if result.is_none() && write == roadsnitch_proto::assignment::END {
            self.showing_app = false;
            self.note("assignments done; showing the dash's own screen");
            return (None, Some(Function::ModeDash));
        }
        (result, None)
    }

    /// A write to the DataCommunication ControlPoint; returns the receipt.
    pub fn screen_write(&mut self, write: &[u8]) -> Option<[u8; 3]> {
        match decode::decode(write) {
            Ok(d) => {
                self.note(format!(
                    "→ screen {:?} #{}: {}",
                    kind(&d.body),
                    d.id,
                    hex(write)
                ));
                match d.body {
                    // As the CBR650R's TFT does: acknowledged, not drawn,
                    // and the screen before stays (seen for a menu screen
                    // in build 42 and a live screen in build 94).
                    Command::Live(_) | Command::Menu(_) if icon_and_two_lines(&d.body) => {
                        self.note("  not drawn: an icon with two lines, which the TFT refuses")
                    }
                    Command::Live(_) | Command::Menu(_) => self.screen = Some(write.to_vec()),
                    Command::Popup(p) => {
                        self.popup = (p.icon.is_some() || p.text.is_some()).then(|| write.to_vec())
                    }
                    Command::Indicators(bits) => self.indicators = bits,
                    Command::RequestAppMode => self.showing_app = true,
                }
            }
            Err(e) => self.note(format!("→ screen, unreadable ({e}): {}", hex(write))),
        }
        dash::receipt(write)
    }

    /// A press: the function to report, if the press reaches the app.
    pub fn press(&mut self, button: Button) -> Option<Function> {
        let f = match (button, self.showing_app) {
            (Button::LongLeft, false) => {
                self.showing_app = true;
                Some(Function::ModeApp)
            }
            (Button::LongLeft, true) => Some(Function::Menu),
            (Button::LongRight, true) => {
                self.showing_app = false;
                Some(Function::ModeDash)
            }
            (Button::LongDown, _) => Some(Function::VolumeMute),
            (_, false) => None,
            (Button::Up, true) => Some(Function::Previous),
            (Button::Down, true) => Some(Function::Next),
            (Button::Left, true) => Some(Function::Back),
            (Button::Right, true) => Some(Function::Select),
        };
        match f {
            Some(f) => self.note(format!("press {button:?}: sends {f:?}")),
            None => self.note(format!(
                "press {button:?}: the dash's own screen, nothing sent"
            )),
        }
        f
    }

    /// "Reset Bluetooth pairing": forget the key.
    pub fn reset(&mut self) {
        self.key = None;
        self.note("pairing reset: key slot empty");
    }
}

fn kind(c: &Command<'_>) -> &'static str {
    match c {
        Command::Live(_) => "live",
        Command::Menu(_) => "menu",
        Command::Popup(_) => "popup",
        Command::Indicators(_) => "indicators",
        Command::RequestAppMode => "app mode",
    }
}

/// The shape the TFT does not draw: a content icon with both text lines.
/// It draws an icon with one line, and two lines with no icon.
fn icon_and_two_lines(screen: &Command<'_>) -> bool {
    let (icon, line1, line2) = match screen {
        Command::Live(s) => (s.content_icon, s.line1, s.line2),
        Command::Menu(s) => (s.content_icon, s.line1, s.line2),
        _ => return false,
    };
    icon.is_some() && line1.is_some() && line2.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use roadsnitch_proto::assignment;
    use roadsnitch_proto::screen::{self, active_indicators, empty_popup, request_app_mode};
    use roadsnitch_proto::security::{KeyExchange, is_secured};

    #[test]
    fn pairs_once_then_only_validates() {
        let mut rng = rand::rng();
        let mut d = Dash::new(None);
        assert!(!is_secured(&d.security_status()));
        let kx = KeyExchange::new(&mut rng).unwrap();
        let issued = d.security_write(&kx.request()).unwrap();
        let key = kx
            .session_key(&mut rng, &d.data_source(0).unwrap())
            .unwrap();
        assert_eq!(key, issued);
        assert!(is_secured(&d.security_status()));

        // A second exchange is not answered with a key: the slot is full.
        let other = KeyExchange::new(&mut rng).unwrap();
        assert_eq!(d.security_write(&other.request()), None);
        assert!(
            other
                .session_key(&mut rng, &d.data_source(0).unwrap())
                .is_err()
        );

        d.security_write(&key.validation_request());
        assert!(key.validation_result(&d.data_source(0).unwrap()).is_ok());

        let whole = d.data_source(0).unwrap();
        assert_eq!(d.data_source(3).unwrap(), whole[3..]);
        assert_eq!(d.data_source(whole.len()), Some(vec![]));
        assert_eq!(d.data_source(whole.len() + 1), None);

        d.reset();
        assert!(!is_secured(&d.security_status()));
    }

    #[test]
    fn assignments_answer_and_end_on_the_dash_screen() {
        let mut d = Dash::new(None);
        d.showing_app = true;
        for w in assignment::setup_writes(true) {
            let (result, mode) = d.assignment_write(&w);
            assert!(result.is_some());
            assert_eq!(mode, None);
        }
        assert!(d.color(Color::Orange).is_some(), "colours recorded");
        assert_eq!(
            d.assignment_write(&assignment::END),
            (None, Some(Function::ModeDash))
        );
        assert!(!d.showing_app);
    }

    #[test]
    fn screens_are_kept_by_kind() {
        let mut d = Dash::new(None);
        let menu = screen::MenuScreen {
            header_bg: Color::Green,
            header: None,
            body_bg: Color::GreenLight,
            up: None,
            down: None,
            left: None,
            right: None,
            content_icon: None,
            line1: None,
            line2: None,
        }
        .encode(4);
        assert_eq!(d.screen_write(&menu), Some([0x01, 4, 0x01]));
        assert_eq!(d.screen, Some(menu.clone()));
        // An icon with two lines is acknowledged and not drawn, on either
        // kind of screen; with one line, or with no icon, it is.
        let text = |text| {
            Some(screen::Text {
                text,
                color: Color::PureWhite,
            })
        };
        let icon = Some(screen::Tinted {
            icon: screen::Icon::MUSIC,
            tint: Color::PureWhite,
        });
        let shaped = |content_icon, line2, id| {
            screen::MenuScreen {
                header_bg: Color::Green,
                header: None,
                body_bg: Color::GreenLight,
                up: None,
                down: None,
                left: None,
                right: None,
                content_icon,
                line1: text("one"),
                line2,
            }
            .encode(id)
        };
        assert_eq!(
            d.screen_write(&shaped(icon, text("two"), 9)),
            Some([0x01, 9, 0x01])
        );
        assert_eq!(d.screen, Some(menu), "the screen before stays");
        let live = screen::LiveScreen {
            header_bg: Color::Green,
            header: None,
            body_bg: Color::Green,
            left: None,
            right: None,
            content_bg: Color::GreenDark,
            content_icon: icon,
            line1: text("one"),
            line2: text("two"),
        }
        .encode(10);
        d.screen_write(&live);
        assert_ne!(d.screen, Some(live));
        for drawn in [shaped(icon, None, 11), shaped(None, text("two"), 12)] {
            d.screen_write(&drawn);
            assert_eq!(d.screen, Some(drawn));
        }
        d.screen_write(&active_indicators(5, 0x04));
        assert_eq!(d.indicators, 0x04);
        d.screen_write(&empty_popup(6));
        assert_eq!(d.popup, None);
        d.screen_write(&request_app_mode(7));
        assert!(d.showing_app);
        assert!(
            d.screen_write(&[0x0b, 8]).is_some(),
            "unreadable still gets a receipt"
        );
    }

    #[test]
    fn gestures_follow_the_mode() {
        let mut d = Dash::new(None);
        assert_eq!(d.press(Button::Up), None, "the dash's own screen");
        assert_eq!(d.press(Button::LongLeft), Some(Function::ModeApp));
        assert_eq!(d.press(Button::Up), Some(Function::Previous));
        assert_eq!(d.press(Button::Right), Some(Function::Select));
        assert_eq!(d.press(Button::LongLeft), Some(Function::Menu));
        assert_eq!(d.press(Button::LongDown), Some(Function::VolumeMute));
        assert_eq!(d.press(Button::LongRight), Some(Function::ModeDash));
        assert_eq!(d.press(Button::LongRight), None);
        assert_eq!(Button::parse("long-left"), Some(Button::LongLeft));
        assert_eq!(Button::parse("sideways"), None);
    }
}
