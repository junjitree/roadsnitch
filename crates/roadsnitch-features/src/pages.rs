//! The app's pages on the dash and the main menu between them: the menu
//! shows one item per screen, up and down move, select opens, and the menu
//! press comes back. Music opens the playlists the same way, and picking one
//! shows the music page.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use roadsnitch_proto::inbound::Function;
use roadsnitch_proto::screen::{Color, Icon, MenuScreen, Text, Tinted};

use crate::music::{self, Press, Track};
use crate::navigation::{self, Guidance};

/// A main menu entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Music,
    Navigation,
}

/// The main menu, top to bottom.
pub const ITEMS: [Item; 2] = [Item::Music, Item::Navigation];

/// What the dash shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Menu,
    /// One playlist per screen. Between the main menu and the music page
    /// whenever there is a playlist to pick.
    Playlists,
    Music,
    /// The route's guidance, or "No route".
    Navigation,
    /// "End?" over a running route.
    ConfirmEnd,
}

/// What a press asks of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    /// The page changed: send [`Pages::screen`] again.
    Redraw,
    /// A command for the music player.
    Music(Press),
    /// Play the playlist at this index of the list given to
    /// [`Pages::set_playlists`]. The page changed to music: redraw after
    /// acting on it.
    Playlist(usize),
    /// A command for the navigation source. The page may have changed too:
    /// redraw after acting on it.
    Navigation(navigation::Press),
}

/// The page shown, the menu's highlighted item, and the playlists with the
/// one shown. Starts on the main menu, music
/// highlighted: the rider picks a page after connecting.
#[derive(Debug)]
pub struct Pages {
    page: Page,
    selected: usize,
    playlists: Vec<String>,
    playlist: usize,
}

impl Default for Pages {
    fn default() -> Self {
        Self {
            page: Page::Menu,
            selected: 0,
            playlists: Vec::new(),
            playlist: 0,
        }
    }
}

impl Pages {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn page(&self) -> Page {
        self.page
    }

    /// The playlists the playlists page lists, by name, in order. The one
    /// shown stays the same index, or the last if the list got shorter. With
    /// none left there is no list to show: its page gives way to the menu.
    pub fn set_playlists(&mut self, names: Vec<String>) {
        self.playlist = self.playlist.min(names.len().saturating_sub(1));
        self.playlists = names;
        if self.page == Page::Playlists && self.playlists.is_empty() {
            self.open_menu(Item::Music);
        }
    }

    /// The index of the playlist the playlists page shows, or last had
    /// picked.
    pub fn playlist(&self) -> usize {
        self.playlist
    }

    /// `route` says whether a route is running, which decides what the
    /// navigation pages do.
    pub fn press(&mut self, function: Function, route: bool) -> Outcome {
        match self.page {
            Page::Music => match music::press(function) {
                // One level up: the list the music page was picked from,
                // if there is one.
                Some(Press::Menu) if !self.playlists.is_empty() => {
                    self.page = Page::Playlists;
                    Outcome::Redraw
                }
                Some(Press::Menu) => self.open_menu(Item::Music),
                Some(press) => Outcome::Music(press),
                None => Outcome::Nothing,
            },
            Page::Menu => match function {
                Function::Previous if self.selected > 0 => {
                    self.selected -= 1;
                    Outcome::Redraw
                }
                Function::Next if self.selected + 1 < ITEMS.len() => {
                    self.selected += 1;
                    Outcome::Redraw
                }
                Function::Select => {
                    self.page = match ITEMS[self.selected] {
                        // Music plays from a picked playlist; without any
                        // to pick, it is whatever Spotify plays.
                        Item::Music if self.playlists.is_empty() => Page::Music,
                        Item::Music => Page::Playlists,
                        Item::Navigation => Page::Navigation,
                    };
                    Outcome::Redraw
                }
                _ => Outcome::Nothing,
            },
            Page::Playlists => match function {
                Function::Previous if self.playlist > 0 => {
                    self.playlist -= 1;
                    Outcome::Redraw
                }
                Function::Next if self.playlist + 1 < self.playlists.len() => {
                    self.playlist += 1;
                    Outcome::Redraw
                }
                // Playing one shows it on the music page.
                Function::Select if !self.playlists.is_empty() => {
                    self.page = Page::Music;
                    Outcome::Playlist(self.playlist)
                }
                Function::Back | Function::Menu => self.open_menu(Item::Music),
                _ => Outcome::Nothing,
            },
            Page::Navigation | Page::ConfirmEnd if !route => match function {
                Function::Back | Function::Menu => self.open_menu(Item::Navigation),
                _ => Outcome::Nothing,
            },
            Page::Navigation => match function {
                Function::Previous => Outcome::Navigation(navigation::Press::VolumeUp),
                Function::Next => Outcome::Navigation(navigation::Press::VolumeDown),
                Function::Select => Outcome::Navigation(navigation::Press::Repeat),
                Function::Back => {
                    self.page = Page::ConfirmEnd;
                    Outcome::Redraw
                }
                Function::Menu => self.open_menu(Item::Navigation),
                _ => Outcome::Nothing,
            },
            // The confirmation: no goes back to the route,
            // yes ends it.
            Page::ConfirmEnd => match function {
                Function::Back => {
                    self.page = Page::Navigation;
                    Outcome::Redraw
                }
                Function::Select => {
                    self.page = Page::Navigation;
                    Outcome::Navigation(navigation::Press::End)
                }
                Function::Menu => self.open_menu(Item::Navigation),
                _ => Outcome::Nothing,
            },
        }
    }

    /// The menu opens on the item of the page it was opened from.
    fn open_menu(&mut self, from: Item) -> Outcome {
        self.page = Page::Menu;
        self.selected = ITEMS.iter().position(|i| *i == from).unwrap_or(0);
        Outcome::Redraw
    }

    /// One playlist: its name, its place in the list, a left arrow back to
    /// the menu, a right arrow to play it, and up and down arrows where
    /// there is one to move to.
    fn playlists_screen(&self, id: u8) -> Vec<u8> {
        let (base, light) = colors(Item::Music);
        let count = self.playlists.len();
        let place = format!("{} of {count}", self.playlist + 1);
        let name = self.playlists.get(self.playlist).map_or("", String::as_str);
        MenuScreen {
            header_bg: base,
            header: white("Music"),
            body_bg: light,
            up: (self.playlist > 0)
                .then(|| arrow(Icon::MENU_ARROW_UP))
                .flatten(),
            down: (self.playlist + 1 < count)
                .then(|| arrow(Icon::MENU_ARROW_DOWN))
                .flatten(),
            left: arrow(Icon::MENU_ARROW_LEFT),
            right: arrow(Icon::MENU_ARROW_RIGHT),
            content_icon: content(Icon::MUSIC),
            line1: white(name),
            line2: white(&place),
        }
        .encode(id)
    }

    /// The current page's screen command.
    pub fn screen(&self, track: &Track, route: Option<&Guidance>, id: u8) -> Vec<u8> {
        match (self.page, route) {
            (Page::Music, _) => music::screen(track).encode(id),
            (Page::Menu, _) => menu_item(self.selected).encode(id),
            (Page::Playlists, _) => self.playlists_screen(id),
            (Page::Navigation | Page::ConfirmEnd, None) => navigation::idle_screen(id),
            (Page::Navigation, Some(guidance)) => navigation::screen(guidance, id),
            (Page::ConfirmEnd, Some(_)) => navigation::confirm_end_screen(id),
        }
    }
}

/// Each feature's colours: the header in the base
/// colour, the body in the light one.
fn colors(item: Item) -> (Color, Color) {
    match item {
        Item::Music => (Color::Orange, Color::OrangeLight),
        Item::Navigation => (Color::Green, Color::GreenLight),
    }
}

fn white(text: &str) -> Option<Text<'_>> {
    Some(Text {
        text,
        color: Color::PureWhite,
    })
}

/// Arrows are black, content icons white.
fn arrow(icon: Icon) -> Option<Tinted> {
    Some(Tinted {
        icon,
        tint: Color::PureBlack,
    })
}

fn content(icon: Icon) -> Option<Tinted> {
    Some(Tinted {
        icon,
        tint: Color::PureWhite,
    })
}

/// One menu entry when idle: the item's name, its icon, a right arrow to open it, and up
/// and down arrows where there is an item to move to.
fn menu_item(index: usize) -> MenuScreen<'static> {
    let item = ITEMS[index];
    let (base, light) = colors(item);
    let (name, icon) = match item {
        Item::Music => ("Music", Icon::MUSIC),
        Item::Navigation => ("Navigation", Icon::NAVIGATION),
    };
    MenuScreen {
        header_bg: base,
        header: white(name),
        body_bg: light,
        up: (index > 0).then(|| arrow(Icon::MENU_ARROW_UP)).flatten(),
        down: (index + 1 < ITEMS.len())
            .then(|| arrow(Icon::MENU_ARROW_DOWN))
            .flatten(),
        left: None,
        right: arrow(Icon::MENU_ARROW_RIGHT),
        content_icon: content(icon),
        line1: None,
        line2: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Track {
        Track {
            app: "Spotify".into(),
            title: "t".into(),
            artist: "a".into(),
            playing: true,
        }
    }

    fn on_music() -> Pages {
        let mut pages = Pages::new();
        assert_eq!(pages.press(Function::Select, false), Outcome::Redraw);
        assert_eq!(pages.page(), Page::Music, "no playlists: straight to music");
        pages
    }

    #[test]
    fn starts_on_the_menu_with_music_highlighted() {
        let pages = Pages::new();
        assert_eq!((pages.page(), pages.selected), (Page::Menu, 0));
    }

    #[test]
    fn music_presses_pass_through_and_menu_opens() {
        let mut pages = on_music();
        assert_eq!(
            pages.press(Function::Back, false),
            Outcome::Music(Press::TogglePlayPause)
        );
        assert_eq!(
            pages.press(Function::Previous, false),
            Outcome::Music(Press::VolumeUp)
        );
        assert_eq!(pages.press(Function::Menu, false), Outcome::Redraw);
        assert_eq!(pages.page(), Page::Menu);
        assert_eq!(pages.selected, 0, "opened from music, music is highlighted");
    }

    #[test]
    fn menu_moves_within_its_items_and_opens_them() {
        let mut pages = Pages::new();
        assert_eq!(
            pages.press(Function::Previous, false),
            Outcome::Nothing,
            "already at the top"
        );
        assert_eq!(pages.press(Function::Next, false), Outcome::Redraw);
        assert_eq!(
            pages.press(Function::Next, false),
            Outcome::Nothing,
            "already at the bottom"
        );
        assert_eq!(pages.press(Function::Select, false), Outcome::Redraw);
        assert_eq!(pages.page(), Page::Navigation);
        assert_eq!(pages.press(Function::Select, false), Outcome::Nothing);
        assert_eq!(pages.press(Function::Back, false), Outcome::Redraw);
        assert_eq!((pages.page(), pages.selected), (Page::Menu, 1));
        pages.press(Function::Previous, false);
        pages.press(Function::Select, false);
        assert_eq!(pages.page(), Page::Music);
    }

    fn on_playlists(names: &[&str]) -> Pages {
        let mut pages = Pages::new();
        pages.set_playlists(names.iter().map(|n| String::from(*n)).collect());
        pages.press(Function::Select, false);
        assert_eq!(pages.page(), Page::Playlists, "music needs one picked");
        pages
    }

    #[test]
    fn playlists_scroll_within_the_list_and_select_plays_one() {
        let mut pages = on_playlists(&["Road", "Rain"]);
        assert_eq!(
            pages.press(Function::Previous, false),
            Outcome::Nothing,
            "already at the first"
        );
        assert_eq!(pages.press(Function::Next, false), Outcome::Redraw);
        assert_eq!(
            pages.press(Function::Next, false),
            Outcome::Nothing,
            "already at the last"
        );
        assert_eq!(pages.press(Function::Select, false), Outcome::Playlist(1));
        assert_eq!(pages.playlist(), 1);
        assert_eq!(
            pages.page(),
            Page::Music,
            "playing one shows the music page"
        );
    }

    #[test]
    fn menu_on_music_goes_up_to_the_list_where_it_was_left() {
        let mut pages = on_playlists(&["Road", "Rain"]);
        pages.press(Function::Next, false);
        pages.press(Function::Select, false);
        assert_eq!(pages.press(Function::Menu, false), Outcome::Redraw);
        assert_eq!(pages.page(), Page::Playlists);
        assert_eq!(pages.press(Function::Back, false), Outcome::Redraw);
        assert_eq!((pages.page(), pages.selected), (Page::Menu, 0));
        pages.press(Function::Select, false);
        assert_eq!(
            pages.press(Function::Select, false),
            Outcome::Playlist(1),
            "still on the playlist picked"
        );
    }

    #[test]
    fn a_shorter_list_keeps_the_shown_playlist_inside_it() {
        let mut pages = on_playlists(&["A", "B", "C"]);
        pages.press(Function::Next, false);
        pages.press(Function::Next, false);
        pages.set_playlists(alloc::vec![String::from("A")]);
        assert_eq!(pages.press(Function::Select, false), Outcome::Playlist(0));
    }

    #[test]
    fn a_list_emptied_while_shown_gives_way_to_the_menu() {
        let mut pages = on_playlists(&["A"]);
        pages.set_playlists(Vec::new());
        assert_eq!((pages.page(), pages.selected), (Page::Menu, 0));
    }

    #[test]
    fn playlists_screen_bytes() {
        let mut pages = on_playlists(&["Road", "Rain"]);
        pages.press(Function::Next, false);
        // Header orange, "Music" in white, menu body, body orange-light;
        // black up arrow, no down arrow (last one), black left and right
        // arrows, white music icon, the name and its place in white.
        let mut expected = alloc::vec![0x01, 0x07, 0x0e, 5];
        expected.extend_from_slice(b"Music");
        expected.extend_from_slice(&[
            0x00, 0x01, 0x0d, 0x03, 0x01, 0x00, 0x01, 0x01, 0x02, 0x01, 0x03, 0x00, 4,
        ]);
        expected.extend_from_slice(b"Rain");
        expected.extend_from_slice(&[0x00, 6]);
        expected.extend_from_slice(b"2 of 2");
        expected.push(0x00);
        assert_eq!(pages.screen(&track(), None, 7), expected);
    }

    #[test]
    fn menu_screen_bytes() {
        let pages = Pages::new();
        // Header orange, "Music" in white, menu body, body orange-light; no up
        // arrow (first item), black down and right arrows, white music icon,
        // no lines.
        let mut expected = alloc::vec![0x01, 0x07, 0x0e, 5];
        expected.extend_from_slice(b"Music");
        expected.extend_from_slice(&[
            0x00, 0x01, 0x0d, 0x00, 0x04, 0x01, 0x00, 0x02, 0x01, 0x03, 0x00, 0x00, 0x00,
        ]);
        assert_eq!(pages.screen(&track(), None, 7), expected);
    }

    #[test]
    fn music_page_draws_the_music_screen() {
        let pages = on_music();
        assert_eq!(
            pages.screen(&track(), None, 3),
            music::screen(&track()).encode(3)
        );
    }

    fn route() -> Guidance {
        Guidance {
            maneuver: navigation::Maneuver::Straight,
            distance_m: 500,
            road: alloc::string::String::new(),
        }
    }

    fn on_navigation() -> Pages {
        let mut pages = Pages::new();
        pages.press(Function::Next, true);
        pages.press(Function::Select, true);
        assert_eq!(pages.page(), Page::Navigation);
        pages
    }

    #[test]
    fn route_presses_and_ending_it_needs_a_yes() {
        use navigation::Press as Nav;
        let mut pages = on_navigation();
        assert_eq!(
            pages.press(Function::Select, true),
            Outcome::Navigation(Nav::Repeat)
        );
        assert_eq!(
            pages.press(Function::Previous, true),
            Outcome::Navigation(Nav::VolumeUp)
        );
        assert_eq!(pages.press(Function::Back, true), Outcome::Redraw);
        assert_eq!(pages.page(), Page::ConfirmEnd);
        assert_eq!(pages.press(Function::Back, true), Outcome::Redraw, "no");
        assert_eq!(pages.page(), Page::Navigation);
        pages.press(Function::Back, true);
        assert_eq!(
            pages.press(Function::Select, true),
            Outcome::Navigation(Nav::End),
            "yes"
        );
        assert_eq!(pages.page(), Page::Navigation);
    }

    #[test]
    fn without_a_route_back_leaves_for_the_menu() {
        let mut pages = on_navigation();
        assert_eq!(pages.press(Function::Select, false), Outcome::Nothing);
        assert_eq!(pages.press(Function::Back, false), Outcome::Redraw);
        assert_eq!(pages.page(), Page::Menu);
        // A route that ends while "End?" shows leaves the rider on "No route".
        let mut pages = on_navigation();
        pages.press(Function::Back, true);
        assert_eq!(pages.screen(&track(), None, 0), navigation::idle_screen(0));
        assert_eq!(pages.press(Function::Back, false), Outcome::Redraw);
        assert_eq!(pages.page(), Page::Menu);
    }

    #[test]
    fn navigation_pages_draw_by_route() {
        let mut pages = on_navigation();
        let r = route();
        assert_eq!(
            pages.screen(&track(), Some(&r), 1),
            navigation::screen(&r, 1)
        );
        assert_eq!(pages.screen(&track(), None, 1), navigation::idle_screen(1));
        pages.press(Function::Back, true);
        assert_eq!(
            pages.screen(&track(), Some(&r), 1),
            navigation::confirm_end_screen(1)
        );
    }
}
