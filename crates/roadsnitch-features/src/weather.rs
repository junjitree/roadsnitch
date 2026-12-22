//! The weather page: now and the coming hours, one reading per screen, in
//! the shape the TFT draws (an icon with one line). Silent: the official
//! app reads its weather out, which this does not.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use roadsnitch_proto::inbound::Function;
use roadsnitch_proto::screen::{Color, Icon, MenuScreen, Text, Tinted};

/// Weather colours, as the official app's.
pub(crate) const BASE: Color = Color::Grey;
pub(crate) const LIGHT: Color = Color::GreyLight;

/// What the sky does, as far as the TFT has an icon for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sky {
    Sunny,
    /// A clear sky at night.
    Clear,
    SunAndCloud,
    Cloudy,
    Rain,
    Storm,
    Snow,
    Fog,
}

impl Sky {
    /// From a WMO weather interpretation code as Open-Meteo lists them
    /// (its documentation, read 2026-12-22), and whether it is day. `None`
    /// for a code that list does not have.
    pub fn from_wmo(code: u8, day: bool) -> Option<Sky> {
        Some(match code {
            0 | 1 if day => Sky::Sunny,
            0 | 1 => Sky::Clear,
            2 if day => Sky::SunAndCloud,
            2 | 3 => Sky::Cloudy,
            45 | 48 => Sky::Fog,
            51 | 53 | 55 | 56 | 57 | 61 | 63 | 65 | 66 | 67 | 80 | 81 | 82 => Sky::Rain,
            71 | 73 | 75 | 77 | 85 | 86 => Sky::Snow,
            95 | 96 | 97 | 99 => Sky::Storm,
            _ => return None,
        })
    }

    fn icon(self) -> Icon {
        match self {
            Sky::Sunny => Icon::WEATHER_SUNNY,
            Sky::Clear => Icon::WEATHER_CLEAR,
            Sky::SunAndCloud => Icon::WEATHER_SUN_AND_CLOUD,
            Sky::Cloudy => Icon::WEATHER_CLOUDY,
            Sky::Rain => Icon::WEATHER_RAIN,
            Sky::Storm => Icon::WEATHER_STORM,
            Sky::Snow => Icon::WEATHER_SNOW,
            Sky::Fog => Icon::WEATHER_FOG,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Sky::Sunny => "Sunny",
            Sky::Clear => "Clear",
            Sky::SunAndCloud => "Some cloud",
            Sky::Cloudy => "Cloudy",
            Sky::Rain => "Rain",
            Sky::Storm => "Storm",
            Sky::Snow => "Snow",
            Sky::Fog => "Fog",
        }
    }
}

/// The weather at one hour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    /// Hours from now; 0 is now.
    pub hours_ahead: u8,
    /// In the rider's unit, rounded.
    pub degrees: i16,
    pub sky: Sky,
}

/// What is known of the weather.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Forecast {
    /// Asked for and not yet answered.
    #[default]
    Fetching,
    /// No position, no network or no answer.
    Unavailable,
    Known {
        /// Where the readings are for; may be empty.
        place: String,
        /// 'C' or 'F'.
        unit: char,
        /// Soonest first; not empty.
        readings: Vec<Reading>,
    },
}

/// What a press on the weather page asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    Redraw,
    /// Back to the main menu.
    Leave,
}

/// The weather page: the forecast and which reading shows.
#[derive(Debug, Clone, Default)]
pub struct Weather {
    forecast: Forecast,
    shown: usize,
}

impl Weather {
    /// A new forecast, shown from its first reading. One with no readings
    /// counts as unavailable.
    pub fn set(&mut self, forecast: Forecast) {
        self.forecast = match forecast {
            Forecast::Known { readings, .. } if readings.is_empty() => Forecast::Unavailable,
            other => other,
        };
        self.shown = 0;
    }

    fn readings(&self) -> &[Reading] {
        match &self.forecast {
            Forecast::Known { readings, .. } => readings,
            _ => &[],
        }
    }

    /// Up and down move through the hours, back and menu leave. Opening
    /// the page again is how the weather is asked for again.
    pub fn press(&mut self, function: Function) -> Outcome {
        match function {
            Function::Previous if self.shown > 0 => {
                self.shown -= 1;
                Outcome::Redraw
            }
            Function::Next if self.shown + 1 < self.readings().len() => {
                self.shown += 1;
                Outcome::Redraw
            }
            Function::Back | Function::Menu => Outcome::Leave,
            _ => Outcome::Nothing,
        }
    }

    /// The page: a reading's icon over "Now 31°C Cloudy" or "+3 h 29°C
    /// Rain", headed by the place; or that the weather is being fetched,
    /// or is not to be had. Whether the TFT's font has the degree sign is
    /// not known: the official app's texts use it.
    pub fn screen(&self, id: u8) -> Vec<u8> {
        let (header, icon, line, up, down) = match &self.forecast {
            Forecast::Fetching => (
                "Weather",
                Icon::LOADING,
                String::from("Fetching weather"),
                false,
                false,
            ),
            Forecast::Unavailable => (
                "Weather",
                Icon::NO_WEATHER,
                String::from("Weather unavailable"),
                false,
                false,
            ),
            Forecast::Known {
                place,
                unit,
                readings,
            } => {
                let reading = readings[self.shown];
                let when = match reading.hours_ahead {
                    0 => String::from("Now"),
                    hours => format!("+{hours} h"),
                };
                (
                    if place.is_empty() { "Weather" } else { place },
                    reading.sky.icon(),
                    format!(
                        "{when} {}\u{b0}{unit} {}",
                        reading.degrees,
                        reading.sky.name()
                    ),
                    self.shown > 0,
                    self.shown + 1 < readings.len(),
                )
            }
        };
        let black = |icon| Tinted {
            icon,
            tint: Color::PureBlack,
        };
        let white = |text| Text {
            text,
            color: Color::PureWhite,
        };
        MenuScreen {
            header_bg: BASE,
            header: Some(white(header)),
            body_bg: LIGHT,
            up: up.then(|| black(Icon::MENU_ARROW_UP)),
            down: down.then(|| black(Icon::MENU_ARROW_DOWN)),
            left: Some(black(Icon::MENU_ARROW_LEFT)),
            right: None,
            content_icon: Some(Tinted {
                icon,
                tint: Color::PureWhite,
            }),
            line1: Some(white(&line)),
            line2: None,
        }
        .encode(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Forecast {
        Forecast::Known {
            place: "Makati".into(),
            unit: 'C',
            readings: alloc::vec![
                Reading {
                    hours_ahead: 0,
                    degrees: 31,
                    sky: Sky::Cloudy,
                },
                Reading {
                    hours_ahead: 3,
                    degrees: -2,
                    sky: Sky::Rain,
                },
            ],
        }
    }

    #[test]
    fn every_listed_code_has_a_sky_and_no_other_does() {
        // Open-Meteo's table of WMO codes, as its documentation lists it.
        let listed = [
            (0, Sky::Sunny, Sky::Clear),
            (1, Sky::Sunny, Sky::Clear),
            (2, Sky::SunAndCloud, Sky::Cloudy),
            (3, Sky::Cloudy, Sky::Cloudy),
            (45, Sky::Fog, Sky::Fog),
            (48, Sky::Fog, Sky::Fog),
            (51, Sky::Rain, Sky::Rain),
            (53, Sky::Rain, Sky::Rain),
            (55, Sky::Rain, Sky::Rain),
            (56, Sky::Rain, Sky::Rain),
            (57, Sky::Rain, Sky::Rain),
            (61, Sky::Rain, Sky::Rain),
            (63, Sky::Rain, Sky::Rain),
            (65, Sky::Rain, Sky::Rain),
            (66, Sky::Rain, Sky::Rain),
            (67, Sky::Rain, Sky::Rain),
            (71, Sky::Snow, Sky::Snow),
            (73, Sky::Snow, Sky::Snow),
            (75, Sky::Snow, Sky::Snow),
            (77, Sky::Snow, Sky::Snow),
            (80, Sky::Rain, Sky::Rain),
            (81, Sky::Rain, Sky::Rain),
            (82, Sky::Rain, Sky::Rain),
            (85, Sky::Snow, Sky::Snow),
            (86, Sky::Snow, Sky::Snow),
            (95, Sky::Storm, Sky::Storm),
            (96, Sky::Storm, Sky::Storm),
            (97, Sky::Storm, Sky::Storm),
            (99, Sky::Storm, Sky::Storm),
        ];
        for code in 0..=u8::MAX {
            let expected = listed.iter().find(|(listed, ..)| *listed == code);
            assert_eq!(
                Sky::from_wmo(code, true),
                expected.map(|(_, day, _)| *day),
                "{code} by day"
            );
            assert_eq!(
                Sky::from_wmo(code, false),
                expected.map(|(_, _, night)| *night),
                "{code} by night"
            );
        }
    }

    #[test]
    fn screen_bytes() {
        let mut weather = Weather::default();
        weather.set(known());
        // Grey header with the place in white, menu body, grey-light; no
        // up arrow, black down and left arrows, no right; the cloudy icon
        // in white, the line in white, no second line.
        let mut expected = alloc::vec![0x01, 7, 0x11, 6];
        expected.extend_from_slice(b"Makati");
        expected.extend_from_slice(&[0x00, 0x01, 0x10]);
        expected.extend_from_slice(&[0x00, 0x04, 0x01, 0x01, 0x01, 0x00]);
        expected.extend_from_slice(&[13, 0x00, 16]);
        expected.extend_from_slice("Now 31\u{b0}C Cloudy".as_bytes());
        expected.extend_from_slice(&[0x00, 0x00]);
        assert_eq!(weather.screen(7), expected);
        assert_eq!(weather.press(Function::Next), Outcome::Redraw);
        let next = weather.screen(7);
        let line = "+3 h -2\u{b0}C Rain".as_bytes();
        assert!(
            next.windows(line.len()).any(|w| w == line),
            "the later hour"
        );
        assert_eq!(next[13..17], [0x03, 0x01, 0x00, 0x01], "up, no down");
    }

    #[test]
    fn presses_move_and_leave() {
        let mut weather = Weather::default();
        // Being fetched: nothing to move through.
        for function in [Function::Previous, Function::Next, Function::Select] {
            assert_eq!(weather.press(function), Outcome::Nothing);
        }
        assert_eq!(weather.press(Function::Back), Outcome::Leave);
        weather.set(known());
        assert_eq!(weather.press(Function::Previous), Outcome::Nothing);
        assert_eq!(weather.press(Function::Next), Outcome::Redraw);
        assert_eq!(weather.press(Function::Next), Outcome::Nothing, "the last");
        assert_eq!(weather.press(Function::Select), Outcome::Nothing);
        assert_eq!(weather.press(Function::Menu), Outcome::Leave);
        weather.set(Forecast::Fetching);
        let fetching = weather.screen(0);
        assert!(fetching.windows(16).any(|w| w == b"Fetching weather"));
        // No readings is no weather.
        weather.set(Forecast::Known {
            place: String::new(),
            unit: 'C',
            readings: Vec::new(),
        });
        let none = weather.screen(0);
        assert!(none.windows(19).any(|w| w == b"Weather unavailable"));
        assert_eq!(weather.press(Function::Next), Outcome::Nothing);
    }
}
