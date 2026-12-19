//! Reading screen commands back, as the TFT does: the inverse of the
//! encoders in [`super`]. Text borrows from the bytes read.

use super::{
    ACTIVE_INDICATORS, Action, BODY_LIVE, BODY_MENU, Color, Icon, LiveScreen, MYSTERY_BOX,
    MenuScreen, POP_UP, Popup, REQUEST_APP_MODE, Text, Tinted,
};
use crate::Error;

/// A decoded DataCommunication ControlPoint write.
#[derive(Debug, Clone, Copy)]
pub enum Command<'a> {
    Live(LiveScreen<'a>),
    Menu(MenuScreen<'a>),
    Popup(Popup<'a>),
    /// Status icon bits (see [`super::indicator`]).
    Indicators(u8),
    RequestAppMode,
}

/// A command and its request ID.
#[derive(Debug, Clone, Copy)]
pub struct Decoded<'a> {
    /// The command byte, echoed in the receipt.
    pub command: u8,
    pub id: u8,
    pub body: Command<'a>,
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Result<u8, Error> {
        let b = *self.bytes.get(self.at).ok_or(Error::Length {
            expected: self.at + 1,
            actual: self.bytes.len(),
        })?;
        self.at += 1;
        Ok(b)
    }

    fn color(&mut self) -> Result<Color, Error> {
        Color::try_from(self.byte()?)
    }

    fn text(&mut self) -> Result<Option<Text<'a>>, Error> {
        let len = usize::from(self.byte()?);
        if len == 0 {
            return Ok(None);
        }
        let end = self.at + len;
        let raw = self.bytes.get(self.at..end).ok_or(Error::Length {
            expected: end,
            actual: self.bytes.len(),
        })?;
        self.at = end;
        let text = core::str::from_utf8(raw).map_err(|_| Error::Text)?;
        Ok(Some(Text {
            text,
            color: self.color()?,
        }))
    }

    fn tinted(&mut self) -> Result<Option<Tinted>, Error> {
        let icon = Icon(self.byte()?);
        if icon == Icon::NONE {
            return Ok(None);
        }
        Ok(Some(Tinted {
            icon,
            tint: self.color()?,
        }))
    }

    fn action(&mut self) -> Result<Option<Action>, Error> {
        let Some(icon) = self.tinted()? else {
            return Ok(None);
        };
        Ok(Some(Action {
            icon,
            content: Tinted {
                icon: Icon(self.byte()?),
                tint: self.color()?,
            },
            bg: self.color()?,
        }))
    }

    fn at_end(&self) -> bool {
        self.at == self.bytes.len()
    }

    fn finish<T>(self, value: T) -> Result<T, Error> {
        if self.at_end() {
            Ok(value)
        } else {
            Err(Error::Length {
                expected: self.at,
                actual: self.bytes.len(),
            })
        }
    }
}

/// Decode one screen command. Trailing bytes are an error, so a layout this
/// does not know is reported rather than half-read.
pub fn decode(bytes: &[u8]) -> Result<Decoded<'_>, Error> {
    let mut r = Reader { bytes, at: 0 };
    let command = r.byte()?;
    let id = r.byte()?;
    let body = match command {
        MYSTERY_BOX => {
            let header_bg = r.color()?;
            let header = r.text()?;
            match r.byte()? {
                BODY_LIVE => Command::Live(LiveScreen {
                    header_bg,
                    header,
                    body_bg: r.color()?,
                    left: r.action()?,
                    right: r.action()?,
                    content_bg: r.color()?,
                    content_icon: r.tinted()?,
                    line1: r.text()?,
                    line2: r.text()?,
                }),
                BODY_MENU => Command::Menu(MenuScreen {
                    header_bg,
                    header,
                    body_bg: r.color()?,
                    up: r.tinted()?,
                    down: r.tinted()?,
                    left: r.tinted()?,
                    right: r.tinted()?,
                    content_icon: r.tinted()?,
                    line1: r.text()?,
                    line2: r.text()?,
                }),
                value => {
                    return Err(Error::Unknown {
                        field: "body type",
                        value,
                    });
                }
            }
        }
        POP_UP => {
            let bg = r.color()?;
            let icon = r.tinted()?;
            let text = r.text()?;
            let actions = if r.at_end() {
                None
            } else {
                let left = r.action()?.ok_or(Error::Unknown {
                    field: "popup left action",
                    value: 0,
                })?;
                Some((left, r.action()?))
            };
            Command::Popup(Popup {
                bg,
                icon,
                text,
                actions,
            })
        }
        ACTIVE_INDICATORS => {
            r.byte()?;
            Command::Indicators(r.byte()?)
        }
        REQUEST_APP_MODE => Command::RequestAppMode,
        value => {
            return Err(Error::Unknown {
                field: "screen command",
                value,
            });
        }
    };
    r.finish(Decoded { command, id, body })
}

#[cfg(test)]
mod tests {
    use super::super::{active_indicators, empty_popup, request_app_mode};
    use super::*;
    use alloc::vec::Vec;

    fn white(text: &str) -> Option<Text<'_>> {
        Some(Text {
            text,
            color: Color::PureWhite,
        })
    }

    fn action(content: Icon) -> Action {
        Action {
            icon: Tinted {
                icon: Icon::LIVE_ARROW_LEFT,
                tint: Color::PureBlack,
            },
            content: Tinted {
                icon: content,
                tint: Color::PureWhite,
            },
            bg: Color::OrangeLight,
        }
    }

    /// Re-encode what was decoded: the bytes must come back unchanged.
    fn reencode(bytes: &[u8]) -> Vec<u8> {
        let d = decode(bytes).unwrap();
        match d.body {
            Command::Live(s) => s.encode(d.id),
            Command::Menu(s) => s.encode(d.id),
            Command::Popup(s) => s.encode(d.id),
            Command::Indicators(bits) => active_indicators(d.id, bits),
            Command::RequestAppMode => request_app_mode(d.id),
        }
    }

    fn live() -> LiveScreen<'static> {
        LiveScreen {
            header_bg: Color::Orange,
            header: white("Spotify"),
            body_bg: Color::Orange,
            left: Some(action(Icon::LIVE_PAUSE)),
            right: Some(action(Icon::LIVE_NEXT)),
            content_bg: Color::OrangeDark,
            content_icon: None,
            line1: white("ある曲"),
            line2: white("Band"),
        }
    }

    #[test]
    fn every_command_round_trips() {
        let menu = MenuScreen {
            header_bg: Color::Green,
            header: white("Navigation"),
            body_bg: Color::GreenLight,
            up: Some(Tinted {
                icon: Icon::MENU_ARROW_UP,
                tint: Color::PureBlack,
            }),
            down: None,
            left: None,
            right: Some(Tinted {
                icon: Icon::MENU_ARROW_RIGHT,
                tint: Color::PureBlack,
            }),
            content_icon: Some(Tinted {
                icon: Icon::NAVIGATION,
                tint: Color::PureWhite,
            }),
            line1: None,
            line2: white("Coming soon"),
        };
        let popup = Popup {
            bg: Color::Grey,
            icon: None,
            text: white("Hi"),
            actions: Some((action(Icon::LIVE_PLAY), Some(action(Icon::LIVE_NEXT)))),
        };
        for bytes in [
            live().encode(3),
            menu.encode(4),
            popup.encode(5),
            Popup {
                actions: None,
                ..popup
            }
            .encode(6),
            empty_popup(7),
            active_indicators(8, 0x04),
            request_app_mode(9),
        ] {
            assert_eq!(reencode(&bytes), bytes);
        }
    }

    #[test]
    fn reads_the_fields() {
        let bytes = live().encode(3);
        let d = decode(&bytes).unwrap();
        assert_eq!((d.command, d.id), (0x01, 3));
        let Command::Live(s) = d.body else {
            panic!("not a live screen: {:?}", d.body)
        };
        assert_eq!(s.header.unwrap().text, "Spotify");
        assert_eq!(s.line1.unwrap().text, "ある曲");
        assert_eq!(s.left.unwrap().content.icon, Icon::LIVE_PAUSE);
        assert_eq!(s.content_bg, Color::OrangeDark);
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        let bytes = live().encode(3);
        assert!(decode(&bytes[..bytes.len() - 1]).is_err(), "cut short");
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(decode(&longer).is_err(), "trailing byte");
        let mut body = bytes.clone();
        body[12] = 0x09;
        assert_eq!(
            decode(&body).unwrap_err(),
            Error::Unknown {
                field: "body type",
                value: 0x09
            }
        );
        assert!(decode(&[0x0b, 0]).is_err(), "firmware update is not ours");
        assert!(decode(&[0x02, 0, 0, 0, 1, 0xff, 0]).is_err(), "bad UTF-8");
    }
}
