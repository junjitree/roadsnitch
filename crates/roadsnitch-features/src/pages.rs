//! The app's pages on the dash and the main menu between them: the menu
//! shows one item per screen, up and down move, select opens, and the menu
//! press comes back. Music opens a list the same way: what plays now, then
//! each playlist, and picking one shows the music page. Navigation without a
//! route lists the places a route can be started to.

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
    /// What to play, one entry per screen: "Now playing", then each
    /// playlist. Between the main menu and the music page.
    Playlists,
    Music,
    /// The route's guidance; without a route, the places to start one to,
    /// a notice about one being started, or "No route".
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
    /// Start a route to the place at this index of the list given to
    /// [`Pages::set_places`].
    Place(usize),
}

/// The page shown, the menu's highlighted item, and the playlists with the
/// entry of their page that is shown. Starts on the main menu, music
/// highlighted: the rider picks a page after connecting.
#[derive(Debug)]
pub struct Pages {
    page: Page,
    selected: usize,
    playlists: Vec<String>,
    /// On the playlists page: 0 is "Now playing", then the playlists in
    /// order.
    entry: usize,
    /// The places a route can be started to from the dash, by name.
    places: Vec<String>,
    /// The one of `places` the navigation page shows.
    place: usize,
    /// Two lines shown in place of the places while no route runs: how a
    /// route asked for from the dash is coming along.
    notice: Option<(String, String)>,
}

impl Default for Pages {
    fn default() -> Self {
        Self {
            page: Page::Menu,
            selected: 0,
            playlists: Vec::new(),
            entry: 0,
            places: Vec::new(),
            place: 0,
            notice: None,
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

    /// The playlists the playlists page lists, by name, in order. The entry
    /// shown stays in place, or becomes the last if the list got shorter.
    pub fn set_playlists(&mut self, names: Vec<String>) {
        self.entry = self.entry.min(names.len());
        self.playlists = names;
    }

    /// The index of the playlist the playlists page shows or last had
    /// picked; 0 too while it shows "Now playing".
    pub fn playlist(&self) -> usize {
        self.entry.saturating_sub(1)
    }

    /// The places the navigation page lists while no route runs, by name,
    /// in order. The one shown stays in place, or becomes the last if the
    /// list got shorter.
    pub fn set_places(&mut self, names: Vec<String>) {
        self.place = self.place.min(names.len().saturating_sub(1));
        self.places = names;
    }

    /// The index of the place the navigation page shows or last had picked.
    pub fn place(&self) -> usize {
        self.place
    }

    /// Two lines for the navigation page to show while no route runs, or
    /// `None` for the places again.
    pub fn set_notice(&mut self, notice: Option<(String, String)>) {
        self.notice = notice;
    }

    /// `route` says whether a route is running, which decides what the
    /// navigation pages do.
    pub fn press(&mut self, function: Function, route: bool) -> Outcome {
        match self.page {
            Page::Music => match music::press(function) {
                // One level up: the list the music page was picked from.
                Some(Press::Menu) => {
                    self.page = Page::Playlists;
                    Outcome::Redraw
                }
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
                        // On "Now playing", so a second select reaches the
                        // music page without changing what plays.
                        Item::Music => {
                            self.entry = 0;
                            Page::Playlists
                        }
                        Item::Navigation => Page::Navigation,
                    };
                    Outcome::Redraw
                }
                _ => Outcome::Nothing,
            },
            Page::Playlists => match function {
                Function::Previous if self.entry > 0 => {
                    self.entry -= 1;
                    Outcome::Redraw
                }
                Function::Next if self.entry < self.playlists.len() => {
                    self.entry += 1;
                    Outcome::Redraw
                }
                // Either way the music page shows what plays.
                Function::Select => {
                    self.page = Page::Music;
                    match self.entry.checked_sub(1) {
                        Some(playlist) => Outcome::Playlist(playlist),
                        None => Outcome::Redraw,
                    }
                }
                Function::Back | Function::Menu => self.open_menu(Item::Music),
                _ => Outcome::Nothing,
            },
            Page::Navigation | Page::ConfirmEnd if !route => {
                // A route that ended under "End?" leaves nothing to confirm.
                self.page = Page::Navigation;
                match (function, self.notice.is_some()) {
                    // Back from a notice to the places it covers.
                    (Function::Back, true) => {
                        self.notice = None;
                        Outcome::Redraw
                    }
                    (Function::Back | Function::Menu, _) => self.open_menu(Item::Navigation),
                    (Function::Previous, false) if self.place > 0 => {
                        self.place -= 1;
                        Outcome::Redraw
                    }
                    (Function::Next, false) if self.place + 1 < self.places.len() => {
                        self.place += 1;
                        Outcome::Redraw
                    }
                    (Function::Select, false) if !self.places.is_empty() => {
                        Outcome::Place(self.place)
                    }
                    _ => Outcome::Nothing,
                }
            }
            Page::Navigation => match function {
                Function::Previous => Outcome::Navigation(navigation::Press::VolumeUp),
                Function::Next => Outcome::Navigation(navigation::Press::VolumeDown),
                Function::Select => Outcome::Navigation(navigation::Press::Repeat),
                // As on the music page, so the music can be stopped
                // without leaving the route.
                Function::VolumeMute => Outcome::Music(Press::TogglePlayPause),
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

    /// One entry of the playlists page: "Now playing" with the track, or a
    /// playlist's name with its place among them; a left arrow back to the
    /// menu, a right arrow to pick it, and up and down arrows where there
    /// is an entry to move to.
    fn playlists_screen(&self, track: &Track, id: u8) -> Vec<u8> {
        let (base, light) = colors(Item::Music);
        let count = self.playlists.len();
        let place = format!("{} of {count}", self.entry);
        // "Now playing" is not one of the playlists and does not look like
        // one: its own header and the playing icon. The official app's menu
        // screens carry an icon and one line or two lines and no icon, never
        // an icon and two lines, which the TFT did not draw (2026-12-20).
        let (header, icon, line1, line2) = match self.entry.checked_sub(1) {
            Some(playlist) => (
                "Playlists",
                None,
                self.playlists[playlist].as_str(),
                Some(place.as_str()),
            ),
            None => (
                "Now playing",
                content(Icon::ACTIVE_MUSIC),
                track.title.as_str(),
                None,
            ),
        };
        MenuScreen {
            header_bg: base,
            header: white(header),
            body_bg: light,
            up: (self.entry > 0)
                .then(|| arrow(Icon::MENU_ARROW_UP))
                .flatten(),
            down: (self.entry < count)
                .then(|| arrow(Icon::MENU_ARROW_DOWN))
                .flatten(),
            left: arrow(Icon::MENU_ARROW_LEFT),
            right: arrow(Icon::MENU_ARROW_RIGHT),
            content_icon: icon,
            line1: white(line1),
            line2: line2.and_then(white),
        }
        .encode(id)
    }

    /// The current page's screen command.
    pub fn screen(&self, track: &Track, route: Option<&Guidance>, id: u8) -> Vec<u8> {
        match (self.page, route) {
            (Page::Music, _) => music::screen(track).encode(id),
            (Page::Menu, _) => menu_item(self.selected).encode(id),
            (Page::Playlists, _) => self.playlists_screen(track, id),
            (Page::Navigation | Page::ConfirmEnd, None) => match &self.notice {
                Some((line1, line2)) => navigation::notice_screen(line1, line2, id),
                None => match self.places.get(self.place) {
                    Some(name) => navigation::place_screen(name, self.place, self.places.len(), id),
                    None => navigation::idle_screen(id),
                },
            },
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
        assert_eq!(pages.page(), Page::Playlists);
        assert_eq!(
            pages.press(Function::Select, false),
            Outcome::Redraw,
            "now playing: nothing to play, the music page to show"
        );
        assert_eq!(pages.page(), Page::Music);
        pages
    }

    #[test]
    fn starts_on_the_menu_with_music_highlighted() {
        let pages = Pages::new();
        assert_eq!((pages.page(), pages.selected), (Page::Menu, 0));
    }

    #[test]
    fn music_presses_pass_through_and_menu_goes_up_to_the_list() {
        let mut pages = on_music();
        assert_eq!(
            pages.press(Function::Back, false),
            Outcome::Music(Press::PreviousTrack)
        );
        assert_eq!(
            pages.press(Function::VolumeMute, false),
            Outcome::Music(Press::TogglePlayPause)
        );
        assert_eq!(
            pages.press(Function::Previous, false),
            Outcome::Music(Press::VolumeUp)
        );
        assert_eq!(pages.press(Function::Menu, false), Outcome::Redraw);
        assert_eq!(pages.page(), Page::Playlists);
        assert_eq!(pages.press(Function::Back, false), Outcome::Redraw);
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
        assert_eq!(pages.page(), Page::Playlists);
    }

    fn on_playlists(names: &[&str]) -> Pages {
        let mut pages = Pages::new();
        pages.set_playlists(names.iter().map(|n| String::from(*n)).collect());
        pages.press(Function::Select, false);
        assert_eq!(pages.page(), Page::Playlists);
        pages
    }

    #[test]
    fn playlists_scroll_within_the_list_and_select_plays_one() {
        let mut pages = on_playlists(&["Road", "Rain"]);
        assert_eq!(
            pages.press(Function::Previous, false),
            Outcome::Nothing,
            "already on now playing"
        );
        assert_eq!(pages.press(Function::Next, false), Outcome::Redraw);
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
    fn the_list_reopens_where_it_was_left_and_from_the_menu_on_now_playing() {
        let mut pages = on_playlists(&["Road", "Rain"]);
        pages.press(Function::Next, false);
        pages.press(Function::Select, false);
        assert_eq!(pages.press(Function::Menu, false), Outcome::Redraw);
        assert_eq!(pages.page(), Page::Playlists);
        assert_eq!(
            pages.press(Function::Select, false),
            Outcome::Playlist(0),
            "up from the music page: still on the playlist picked"
        );
        pages.press(Function::Menu, false);
        assert_eq!(pages.press(Function::Back, false), Outcome::Redraw);
        assert_eq!((pages.page(), pages.selected), (Page::Menu, 0));
        pages.press(Function::Select, false);
        assert_eq!(
            pages.press(Function::Select, false),
            Outcome::Redraw,
            "from the menu: on now playing"
        );
    }

    #[test]
    fn no_playlists_leaves_now_playing() {
        let mut pages = on_playlists(&[]);
        assert_eq!(pages.press(Function::Next, false), Outcome::Nothing);
        assert_eq!(pages.press(Function::Select, false), Outcome::Redraw);
        assert_eq!(pages.page(), Page::Music);
    }

    #[test]
    fn a_shorter_list_keeps_the_shown_entry_inside_it() {
        let mut pages = on_playlists(&["A", "B", "C"]);
        for _ in 0..3 {
            pages.press(Function::Next, false);
        }
        pages.set_playlists(alloc::vec![String::from("A")]);
        assert_eq!(pages.press(Function::Select, false), Outcome::Playlist(0));
    }

    #[test]
    fn playlists_screen_bytes() {
        let mut pages = on_playlists(&["Road", "Rain"]);
        // Header orange, "Now playing" in white, menu body, body
        // orange-light; no up arrow (first entry), black down, left and right
        // arrows, white playing icon, the track's title in white, no second
        // line.
        let mut expected = alloc::vec![0x01, 0x07, 0x0e, 11];
        expected.extend_from_slice(b"Now playing");
        expected.extend_from_slice(&[
            0x00, 0x01, 0x0d, 0x00, 0x04, 0x01, 0x01, 0x01, 0x02, 0x01, 94, 0x00, 1, b't', 0x00, 0,
        ]);
        assert_eq!(pages.screen(&track(), None, 7), expected);

        pages.press(Function::Next, false);
        pages.press(Function::Next, false);
        // The last playlist: header orange, "Playlists", body orange-light,
        // an up arrow and no down arrow, no icon, its name and its place
        // among the playlists.
        let mut expected = alloc::vec![0x01, 0x07, 0x0e, 9];
        expected.extend_from_slice(b"Playlists");
        expected.extend_from_slice(&[
            0x00, 0x01, 0x0d, 0x03, 0x01, 0x00, 0x01, 0x01, 0x02, 0x01, 0x00, 4,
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
            left: None,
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
        assert_eq!(
            pages.press(Function::VolumeMute, true),
            Outcome::Music(Press::TogglePlayPause),
            "the music page's play and pause"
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

    fn on_places(names: &[&str]) -> Pages {
        let mut pages = on_navigation();
        pages.set_places(names.iter().map(|n| String::from(*n)).collect());
        pages
    }

    #[test]
    fn places_scroll_within_the_list_and_select_starts_one() {
        let mut pages = on_places(&["Home", "Work"]);
        assert_eq!(
            pages.screen(&track(), None, 1),
            navigation::place_screen("Home", 0, 2, 1)
        );
        assert_eq!(pages.press(Function::Previous, false), Outcome::Nothing);
        assert_eq!(pages.press(Function::Next, false), Outcome::Redraw);
        assert_eq!(
            pages.press(Function::Next, false),
            Outcome::Nothing,
            "already at the last"
        );
        assert_eq!(pages.press(Function::Select, false), Outcome::Place(1));
        assert_eq!(pages.place(), 1);
        assert_eq!(pages.page(), Page::Navigation);
        assert_eq!(pages.press(Function::Back, false), Outcome::Redraw);
        assert_eq!(pages.page(), Page::Menu);
    }

    #[test]
    fn a_notice_covers_the_places_until_back_or_a_route() {
        let mut pages = on_places(&["Home", "Work"]);
        pages.set_notice(Some(("Finding a route".into(), "Home".into())));
        assert_eq!(
            pages.screen(&track(), None, 1),
            navigation::notice_screen("Finding a route", "Home", 1)
        );
        for function in [Function::Next, Function::Select] {
            assert_eq!(pages.press(function, false), Outcome::Nothing);
        }
        let r = route();
        assert_eq!(
            pages.screen(&track(), Some(&r), 1),
            navigation::screen(&r, 1),
            "the route shows over the notice"
        );
        assert_eq!(pages.press(Function::Back, false), Outcome::Redraw);
        assert_eq!(pages.page(), Page::Navigation, "back to the places");
        assert_eq!(
            pages.screen(&track(), None, 1),
            navigation::place_screen("Home", 0, 2, 1)
        );
    }

    #[test]
    fn a_shorter_list_of_places_keeps_the_shown_one_inside_it() {
        let mut pages = on_places(&["A", "B", "C"]);
        pages.press(Function::Next, false);
        pages.press(Function::Next, false);
        pages.set_places(alloc::vec![String::from("A")]);
        assert_eq!(pages.press(Function::Select, false), Outcome::Place(0));
        pages.set_places(Vec::new());
        assert_eq!(pages.press(Function::Select, false), Outcome::Nothing);
        assert_eq!(pages.screen(&track(), None, 0), navigation::idle_screen(0));
    }

    #[test]
    fn a_route_that_ended_under_the_confirmation_leaves_it() {
        let mut pages = on_places(&["Home"]);
        pages.press(Function::Back, true);
        assert_eq!(pages.page(), Page::ConfirmEnd);
        // Starting the next route from there must show it, not "End?".
        assert_eq!(pages.press(Function::Select, false), Outcome::Place(0));
        assert_eq!(pages.page(), Page::Navigation);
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
