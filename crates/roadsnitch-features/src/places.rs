//! Where a route can be started to from the dash while none runs: the
//! rider's shortcuts, each a row that starts a route, then a row each for
//! the favourite and the recent places, which opens their list. One row or
//! one place per screen, as the playlists are.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use roadsnitch_proto::inbound::Function;
use roadsnitch_proto::screen::{Icon, MenuScreen, Tinted};

use crate::navigation::{BASE, LIGHT, arrow, white};

/// A list of places under a row of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    Favorites,
    Recents,
}

impl List {
    fn title(self) -> &'static str {
        match self {
            List::Favorites => "Favorites",
            List::Recents => "Recents",
        }
    }

    /// The dash has no icon for a history; search is the nearest.
    fn icon(self) -> Icon {
        match self {
            List::Favorites => Icon::FAVORITE_PLACE,
            List::Recents => Icon::SEARCH,
        }
    }
}

/// A place with a row of its own, such as home.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    /// What the rider calls it: "Home".
    pub title: String,
    /// The place's own name.
    pub place: String,
}

/// A top-level row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    /// The shortcut at this index.
    Shortcut(usize),
    List(List),
}

/// What a press asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    /// The screen changed.
    Redraw,
    /// Back out of the places.
    Leave,
    /// Start a route to the place at this index of the shortcuts, then the
    /// favourites, then the recents, taken as one list.
    Start(usize),
}

/// The places and what of them shows.
#[derive(Debug, Default)]
pub struct Places {
    shortcuts: Vec<Shortcut>,
    favorites: Vec<String>,
    recents: Vec<String>,
    /// The top-level row shown.
    row: usize,
    /// The list that is open, with the entry of it shown.
    open: Option<(List, usize)>,
    picked: usize,
}

impl Places {
    /// The shortcuts and the names in each list, in order. What shows
    /// stays in place where it still exists; a list left empty closes.
    pub fn set(&mut self, shortcuts: Vec<Shortcut>, favorites: Vec<String>, recents: Vec<String>) {
        self.shortcuts = shortcuts;
        self.favorites = favorites;
        self.recents = recents;
        self.row = self.row.min(self.rows().len().saturating_sub(1));
        self.open = self.open.and_then(|(list, entry)| {
            let last = self.names(list).len().checked_sub(1)?;
            Some((list, entry.min(last)))
        });
    }

    /// The index `Outcome::Start` last gave.
    pub fn picked(&self) -> usize {
        self.picked
    }

    fn names(&self, list: List) -> &[String] {
        match list {
            List::Favorites => &self.favorites,
            List::Recents => &self.recents,
        }
    }

    /// The top-level rows: every shortcut, then each list that has a place.
    fn rows(&self) -> Vec<Row> {
        (0..self.shortcuts.len())
            .map(Row::Shortcut)
            .chain(
                [List::Favorites, List::Recents]
                    .into_iter()
                    .filter(|list| !self.names(*list).is_empty())
                    .map(Row::List),
            )
            .collect()
    }

    /// Where a list's first place sits in the one list `Outcome::Start`
    /// counts through.
    fn offset(&self, list: List) -> usize {
        match list {
            List::Favorites => self.shortcuts.len(),
            List::Recents => self.shortcuts.len() + self.favorites.len(),
        }
    }

    pub fn press(&mut self, function: Function) -> Outcome {
        if let Some((list, entry)) = self.open {
            let count = self.names(list).len();
            return match function {
                Function::Previous if entry > 0 => {
                    self.open = Some((list, entry - 1));
                    Outcome::Redraw
                }
                Function::Next if entry + 1 < count => {
                    self.open = Some((list, entry + 1));
                    Outcome::Redraw
                }
                Function::Select => {
                    self.picked = self.offset(list) + entry;
                    Outcome::Start(self.picked)
                }
                // One level up: the rows.
                Function::Back => {
                    self.open = None;
                    Outcome::Redraw
                }
                Function::Menu => {
                    self.open = None;
                    Outcome::Leave
                }
                _ => Outcome::Nothing,
            };
        }
        let rows = self.rows();
        match function {
            Function::Previous if self.row > 0 => {
                self.row -= 1;
                Outcome::Redraw
            }
            Function::Next if self.row + 1 < rows.len() => {
                self.row += 1;
                Outcome::Redraw
            }
            Function::Select => match rows.get(self.row) {
                Some(Row::Shortcut(index)) => {
                    self.picked = *index;
                    Outcome::Start(self.picked)
                }
                Some(Row::List(list)) => {
                    self.open = Some((*list, 0));
                    Outcome::Redraw
                }
                None => Outcome::Nothing,
            },
            Function::Back | Function::Menu => Outcome::Leave,
            _ => Outcome::Nothing,
        }
    }

    /// What shows, or `None` with no place to offer. Each screen is one
    /// of the two shapes the TFT draws (see `Pages::playlists_screen`): a
    /// list's row is its icon and one line, everything else two lines.
    pub fn screen(&self, id: u8) -> Option<Vec<u8>> {
        if let Some((list, entry)) = self.open {
            let names = self.names(list);
            let place = format!("{} of {}", entry + 1, names.len());
            return Some(screen(
                list.title(),
                (entry, names.len()),
                None,
                &names[entry],
                Some(&place),
                id,
            ));
        }
        let rows = self.rows();
        let at = (self.row, rows.len());
        Some(match rows.get(self.row)? {
            Row::Shortcut(index) => {
                let shortcut = &self.shortcuts[*index];
                // Never one line alone, which is neither shape.
                let place = if shortcut.place.is_empty() {
                    "Saved place"
                } else {
                    &shortcut.place
                };
                screen(GO_TO, at, None, &shortcut.title, Some(place), id)
            }
            Row::List(list) => screen(GO_TO, at, Some(list.icon()), list.title(), None, id),
        })
    }
}

/// The header over the rows.
const GO_TO: &str = "Go to";

/// One row or place: a left arrow back, a right arrow to open or start,
/// and up and down arrows where `at`, an index and a count, has one to
/// move to.
fn screen(
    header: &str,
    (index, count): (usize, usize),
    icon: Option<Icon>,
    line1: &str,
    line2: Option<&str>,
    id: u8,
) -> Vec<u8> {
    MenuScreen {
        header_bg: BASE,
        header: white(header),
        body_bg: LIGHT,
        up: (index > 0).then(|| arrow(Icon::MENU_ARROW_UP)).flatten(),
        down: (index + 1 < count)
            .then(|| arrow(Icon::MENU_ARROW_DOWN))
            .flatten(),
        left: arrow(Icon::MENU_ARROW_LEFT),
        right: arrow(Icon::MENU_ARROW_RIGHT),
        content_icon: icon.map(|icon| Tinted {
            icon,
            tint: roadsnitch_proto::screen::Color::PureWhite,
        }),
        line1: white(line1),
        line2: line2.and_then(white),
    }
    .encode(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| String::from(*n)).collect()
    }

    fn home() -> Shortcut {
        Shortcut {
            title: "Home".into(),
            place: "Maple Court".into(),
        }
    }

    fn places() -> Places {
        let mut places = Places::default();
        places.set(vec![home()], names(&["Cafe", "Gym"]), names(&["Shell"]));
        places
    }

    #[test]
    fn rows_scroll_and_a_shortcut_starts() {
        let mut places = places();
        assert_eq!(places.press(Function::Previous), Outcome::Nothing);
        assert_eq!(places.press(Function::Select), Outcome::Start(0));
        // Home, Favorites, Recents.
        assert_eq!(places.press(Function::Next), Outcome::Redraw);
        assert_eq!(places.press(Function::Next), Outcome::Redraw);
        assert_eq!(places.press(Function::Next), Outcome::Nothing);
        assert_eq!(places.press(Function::Back), Outcome::Leave);
        assert_eq!(places.press(Function::Menu), Outcome::Leave);
    }

    #[test]
    fn a_list_opens_scrolls_starts_and_closes() {
        let mut places = places();
        places.press(Function::Next);
        assert_eq!(places.press(Function::Select), Outcome::Redraw, "opens");
        assert_eq!(places.press(Function::Previous), Outcome::Nothing);
        assert_eq!(places.press(Function::Next), Outcome::Redraw);
        assert_eq!(places.press(Function::Next), Outcome::Nothing);
        // After the one shortcut and the first favourite.
        assert_eq!(places.press(Function::Select), Outcome::Start(2));
        assert_eq!(places.picked(), 2);
        assert_eq!(places.press(Function::Back), Outcome::Redraw, "closes");
        assert_eq!(places.press(Function::Back), Outcome::Leave);
        // Recents count on from the favourites.
        places.press(Function::Next);
        places.press(Function::Select);
        assert_eq!(places.press(Function::Select), Outcome::Start(3));
        assert_eq!(places.press(Function::Menu), Outcome::Leave);
        assert_eq!(
            places.screen(0),
            Some(screen(
                GO_TO,
                (2, 3),
                Some(Icon::SEARCH),
                "Recents",
                None,
                0
            )),
            "left by the menu press, the list is closed"
        );
    }

    #[test]
    fn empty_lists_have_no_row_and_nothing_shows_without_places() {
        let mut places = Places::default();
        assert_eq!(places.screen(0), None);
        assert_eq!(places.press(Function::Select), Outcome::Nothing);
        places.set(Vec::new(), Vec::new(), names(&["Shell"]));
        assert_eq!(places.press(Function::Next), Outcome::Nothing, "one row");
        assert_eq!(places.press(Function::Select), Outcome::Redraw);
        assert_eq!(places.press(Function::Select), Outcome::Start(0));
    }

    #[test]
    fn a_change_keeps_what_shows_inside_what_is_left() {
        let mut places = places();
        places.press(Function::Next);
        places.press(Function::Select);
        places.press(Function::Next);
        // On the second favourite; one is removed.
        places.set(vec![home()], names(&["Cafe"]), names(&["Shell"]));
        assert_eq!(places.press(Function::Select), Outcome::Start(1));
        // The last one goes: the list closes, on a row that still exists.
        places.set(vec![home()], Vec::new(), Vec::new());
        assert_eq!(places.press(Function::Select), Outcome::Start(0));
    }

    #[test]
    fn screen_bytes() {
        let mut places = places();
        // Header green, "Go to" in white, menu body, body green-light; no
        // up arrow (first row), black down, left and right arrows, no
        // icon, the shortcut's title and its place in white.
        let mut expected = vec![0x01, 3, 0x05, 5];
        expected.extend_from_slice(b"Go to");
        expected.extend_from_slice(&[0x00, 0x01, 0x04]);
        expected.extend_from_slice(&[0x00, 0x04, 0x01, 0x01, 0x01, 0x02, 0x01]);
        expected.extend_from_slice(&[0x00, 4]);
        expected.extend_from_slice(b"Home");
        expected.extend_from_slice(&[0x00, 11]);
        expected.extend_from_slice(b"Maple Court");
        expected.push(0x00);
        assert_eq!(places.screen(3), Some(expected));

        places.press(Function::Next);
        // The favourites' row: both arrows now, the white favourite icon,
        // one line.
        let mut expected = vec![0x01, 3, 0x05, 5];
        expected.extend_from_slice(b"Go to");
        expected.extend_from_slice(&[0x00, 0x01, 0x04]);
        expected.extend_from_slice(&[0x03, 0x01, 0x04, 0x01, 0x01, 0x01, 0x02, 0x01]);
        expected.extend_from_slice(&[96, 0x00, 9]);
        expected.extend_from_slice(b"Favorites");
        expected.extend_from_slice(&[0x00, 0x00]);
        assert_eq!(places.screen(3), Some(expected));

        places.press(Function::Select);
        // Its first place: headed by the list, no up arrow, no icon, the
        // name and its place among them.
        let mut expected = vec![0x01, 3, 0x05, 9];
        expected.extend_from_slice(b"Favorites");
        expected.extend_from_slice(&[0x00, 0x01, 0x04]);
        expected.extend_from_slice(&[0x00, 0x04, 0x01, 0x01, 0x01, 0x02, 0x01]);
        expected.extend_from_slice(&[0x00, 4]);
        expected.extend_from_slice(b"Cafe");
        expected.extend_from_slice(&[0x00, 6]);
        expected.extend_from_slice(b"1 of 2");
        expected.push(0x00);
        assert_eq!(places.screen(3), Some(expected));
    }

    #[test]
    fn a_shortcut_without_a_place_name_still_has_two_lines() {
        let mut places = Places::default();
        let unnamed = Shortcut {
            title: "Work".into(),
            place: String::new(),
        };
        places.set(vec![unnamed], Vec::new(), Vec::new());
        assert_eq!(
            places.screen(0),
            Some(screen(GO_TO, (0, 1), None, "Work", Some("Saved place"), 0))
        );
    }
}
