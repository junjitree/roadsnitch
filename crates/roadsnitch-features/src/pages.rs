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
use crate::navigation::{self, Guidance, Notice};
use crate::places::{self, Places, Shortcut};
use crate::weather::{self, Forecast, Weather};

/// A main menu entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Music,
    Navigation,
    Weather,
}

/// The main menu, top to bottom, with navigation offered.
pub const ITEMS: [Item; 3] = [Item::Music, Item::Navigation, Item::Weather];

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
    /// The weather now and in the coming hours, or that it is being
    /// fetched or is not to be had.
    Weather,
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
    /// Start a route to the place at this index of the shortcuts, then the
    /// favourites, then the recents given to [`Pages::set_places`], taken
    /// as one list.
    Place(usize),
    /// Fetch the weather and give it to [`Pages::set_weather`]. The page
    /// says it is being fetched: redraw.
    Weather,
}

/// The page shown, the menu's highlighted item, and the playlists with the
/// entry of their page that is shown. Starts on the main menu, music
/// highlighted: the rider picks a page after connecting.
#[derive(Debug)]
pub struct Pages {
    page: Page,
    /// The menu's highlighted item, one of [`Pages::items`].
    selected: Item,
    /// The menu has navigation on it.
    navigation: bool,
    playlists: Vec<String>,
    /// On the playlists page: 0 is "Now playing", then the playlists in
    /// order.
    entry: usize,
    /// Where a route can be started to from the dash.
    places: Places,
    /// Shown in place of the places while no route runs: how a route asked
    /// for from the dash is coming along.
    notice: Option<Notice>,
    /// The directions are spoken: what the guidance screen's right button
    /// shows.
    voice: bool,
    weather: Weather,
}

impl Default for Pages {
    fn default() -> Self {
        Self {
            page: Page::Menu,
            selected: Item::Music,
            navigation: true,
            playlists: Vec::new(),
            entry: 0,
            places: Places::default(),
            notice: None,
            voice: true,
            weather: Weather::default(),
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

    /// Whether the menu offers navigation; it does until told otherwise.
    /// Taken away while its page or menu entry is up, the menu shows music.
    pub fn set_navigation(&mut self, offered: bool) {
        self.navigation = offered;
        if offered {
            return;
        }
        if matches!(self.page, Page::Navigation | Page::ConfirmEnd) {
            self.page = Page::Menu;
        }
        if self.selected == Item::Navigation {
            self.selected = Item::Music;
        }
    }

    /// The main menu's items, top to bottom.
    fn items(&self) -> impl DoubleEndedIterator<Item = Item> + use<> {
        let navigation = self.navigation;
        ITEMS
            .into_iter()
            .filter(move |item| navigation || *item != Item::Navigation)
    }

    /// The menu item above the highlighted one.
    fn above(&self) -> Option<Item> {
        self.items().take_while(|i| *i != self.selected).last()
    }

    /// The menu item below the highlighted one.
    fn below(&self) -> Option<Item> {
        self.items().skip_while(|i| *i != self.selected).nth(1)
    }

    /// Highlight this menu item, if there is one.
    fn highlight(&mut self, item: Option<Item>) -> Outcome {
        let Some(item) = item else {
            return Outcome::Nothing;
        };
        self.selected = item;
        Outcome::Redraw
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

    /// Where a route can be started to while none runs: the shortcuts, then
    /// the names of the favourite and of the recent places, each in order.
    pub fn set_places(
        &mut self,
        shortcuts: Vec<Shortcut>,
        favorites: Vec<String>,
        recents: Vec<String>,
    ) {
        self.places.set(shortcuts, favorites, recents);
    }

    /// The index [`Outcome::Place`] last gave.
    pub fn place(&self) -> usize {
        self.places.picked()
    }

    /// What the navigation page says while no route runs, or `None` for
    /// the places again.
    pub fn set_notice(&mut self, notice: Option<Notice>) {
        self.notice = notice;
    }

    /// Whether the directions are spoken, for the guidance screen's button.
    pub fn set_voice(&mut self, voice: bool) {
        self.voice = voice;
    }

    /// The route ended without a press: nothing is left for "End?" to ask
    /// about, and it must not come back over the next route.
    pub fn route_ended(&mut self) {
        if self.page == Page::ConfirmEnd {
            self.page = Page::Navigation;
        }
    }

    /// The answer to [`Outcome::Weather`].
    pub fn set_weather(&mut self, forecast: Forecast) {
        self.weather.set(forecast);
    }

    /// `route` says whether a route is running, which decides what the
    /// navigation pages do.
    pub fn press(&mut self, function: Function, route: bool) -> Outcome {
        // Play and pause on every page, as on the music page: the rider
        // should not have to find that page to stop the music.
        if matches!(function, Function::VolumeMute) {
            return Outcome::Music(Press::TogglePlayPause);
        }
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
                Function::Previous => self.highlight(self.above()),
                Function::Next => self.highlight(self.below()),
                Function::Select => {
                    self.page = match self.selected {
                        // On "Now playing", so a second select reaches the
                        // music page without changing what plays.
                        Item::Music => {
                            self.entry = 0;
                            Page::Playlists
                        }
                        Item::Navigation => Page::Navigation,
                        // Asked for each time the page is opened: what
                        // was fetched earlier may be hours old.
                        Item::Weather => {
                            self.page = Page::Weather;
                            self.weather.set(Forecast::Fetching);
                            return Outcome::Weather;
                        }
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
                if self.notice.is_some() {
                    return match function {
                        // Back from a notice to the places it covers. From
                        // "Finding a route" that also calls the route off,
                        // or it would start under the rider all the same.
                        Function::Back => match self.notice.take() {
                            Some(Notice::Finding(_)) => Outcome::Navigation(navigation::Press::End),
                            _ => Outcome::Redraw,
                        },
                        Function::Menu => self.open_menu(Item::Navigation),
                        _ => Outcome::Nothing,
                    };
                }
                match self.places.press(function) {
                    places::Outcome::Nothing => Outcome::Nothing,
                    places::Outcome::Redraw => Outcome::Redraw,
                    places::Outcome::Leave => self.open_menu(Item::Navigation),
                    places::Outcome::Start(place) => Outcome::Place(place),
                }
            }
            Page::Navigation => match function {
                Function::Previous => Outcome::Navigation(navigation::Press::VolumeUp),
                Function::Next => Outcome::Navigation(navigation::Press::VolumeDown),
                Function::Select => Outcome::Navigation(navigation::Press::ToggleVoice),
                Function::Back => {
                    self.page = Page::ConfirmEnd;
                    Outcome::Redraw
                }
                Function::Menu => self.open_menu(Item::Navigation),
                _ => Outcome::Nothing,
            },
            Page::Weather => match self.weather.press(function) {
                weather::Outcome::Nothing => Outcome::Nothing,
                weather::Outcome::Redraw => Outcome::Redraw,
                weather::Outcome::Leave => self.open_menu(Item::Weather),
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
        self.selected = from;
        Outcome::Redraw
    }

    /// The menu's highlighted entry: the item's name, its icon, a right
    /// arrow to open it, and up and down arrows where there is an item to
    /// move to.
    fn menu_item(&self) -> MenuScreen<'static> {
        let (base, light) = colors(self.selected);
        let (name, icon) = match self.selected {
            Item::Music => ("Music", Icon::MUSIC),
            Item::Navigation => ("Navigation", Icon::NAVIGATION),
            Item::Weather => ("Weather", Icon::FORECAST),
        };
        MenuScreen {
            header_bg: base,
            header: white(name),
            body_bg: light,
            up: self.above().and_then(|_| arrow(Icon::MENU_ARROW_UP)),
            down: self.below().and_then(|_| arrow(Icon::MENU_ARROW_DOWN)),
            left: None,
            right: arrow(Icon::MENU_ARROW_RIGHT),
            content_icon: content(icon),
            line1: None,
            line2: None,
        }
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
            (Page::Menu, _) => self.menu_item().encode(id),
            (Page::Playlists, _) => self.playlists_screen(track, id),
            (Page::Navigation | Page::ConfirmEnd, None) => match &self.notice {
                Some(notice) => notice.screen(id),
                None => self
                    .places
                    .screen(id)
                    .unwrap_or_else(|| navigation::idle_screen(id)),
            },
            (Page::Navigation, Some(guidance)) => navigation::screen(guidance, self.voice, id),
            (Page::ConfirmEnd, Some(_)) => navigation::confirm_end_screen(id),
            (Page::Weather, _) => self.weather.screen(id),
        }
    }
}

/// Each feature's colours: the header in the base
/// colour, the body in the light one.
fn colors(item: Item) -> (Color, Color) {
    match item {
        Item::Music => (Color::Orange, Color::OrangeLight),
        Item::Navigation => (Color::Green, Color::GreenLight),
        Item::Weather => (weather::BASE, weather::LIGHT),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_is_fetched_each_time_it_is_opened() {
        let mut pages = Pages::new();
        let item = ITEMS.iter().position(|i| *i == Item::Weather).unwrap();
        for _ in 0..item {
            assert_eq!(pages.press(Function::Next, false), Outcome::Redraw);
        }
        assert_eq!(pages.press(Function::Next, false), Outcome::Nothing, "last");
        assert_eq!(pages.press(Function::Select, false), Outcome::Weather);
        assert_eq!(pages.page(), Page::Weather);
        let fetching = pages.screen(&track(), None, 0);
        pages.set_weather(Forecast::Known {
            place: "Makati".into(),
            unit: 'C',
            readings: alloc::vec![weather::Reading {
                hours_ahead: 0,
                degrees: 31,
                sky: weather::Sky::Cloudy,
            }],
        });
        assert_ne!(pages.screen(&track(), None, 0), fetching);
        // Back leaves for the menu, on weather.
        assert_eq!(pages.press(Function::Back, false), Outcome::Redraw);
        assert_eq!((pages.page(), pages.selected), (Page::Menu, Item::Weather));
        // Opened again, what was known is not shown as if it were new.
        assert_eq!(pages.press(Function::Select, false), Outcome::Weather);
        assert_eq!(pages.screen(&track(), None, 0), fetching);
    }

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
        assert_eq!((pages.page(), pages.selected), (Page::Menu, Item::Music));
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
        assert_eq!(
            pages.selected,
            Item::Music,
            "opened from music, music is highlighted"
        );
    }

    #[test]
    fn menu_moves_within_its_items_and_opens_them() {
        let mut pages = Pages::new();
        assert_eq!(
            pages.press(Function::Previous, false),
            Outcome::Nothing,
            "already at the top"
        );
        // The bottom is weather's: `weather_is_fetched_each_time_it_is_opened`.
        assert_eq!(pages.press(Function::Next, false), Outcome::Redraw);
        assert_eq!(pages.press(Function::Select, false), Outcome::Redraw);
        assert_eq!(pages.page(), Page::Navigation);
        assert_eq!(pages.press(Function::Select, false), Outcome::Nothing);
        assert_eq!(pages.press(Function::Back, false), Outcome::Redraw);
        assert_eq!(
            (pages.page(), pages.selected),
            (Page::Menu, Item::Navigation)
        );
        pages.press(Function::Previous, false);
        pages.press(Function::Select, false);
        assert_eq!(pages.page(), Page::Playlists);
    }

    #[test]
    fn without_navigation_the_menu_goes_from_music_to_weather() {
        let mut pages = Pages::new();
        pages.set_navigation(false);
        assert_eq!(pages.press(Function::Next, false), Outcome::Redraw);
        assert_eq!(pages.selected, Item::Weather);
        assert_eq!(pages.press(Function::Next, false), Outcome::Nothing, "last");
        assert_eq!(pages.press(Function::Previous, false), Outcome::Redraw);
        assert_eq!(pages.selected, Item::Music);
        // Offered again, it is back in its place.
        pages.set_navigation(true);
        pages.press(Function::Next, false);
        assert_eq!(pages.selected, Item::Navigation);
    }

    #[test]
    fn navigation_taken_away_leaves_its_page_and_menu_entry() {
        let mut pages = on_navigation();
        pages.press(Function::Back, true);
        assert_eq!(pages.page(), Page::ConfirmEnd);
        pages.set_navigation(false);
        assert_eq!((pages.page(), pages.selected), (Page::Menu, Item::Music));

        // Other pages stay as they are.
        let mut pages = on_music();
        pages.set_navigation(false);
        assert_eq!(pages.page(), Page::Music);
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
        assert_eq!((pages.page(), pages.selected), (Page::Menu, Item::Music));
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
            Outcome::Navigation(Nav::ToggleVoice)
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

    /// On the navigation page with these recent places and nothing else.
    fn on_places(names: &[&str]) -> Pages {
        let mut pages = on_navigation();
        let recents = names.iter().map(|n| String::from(*n)).collect();
        pages.set_places(Vec::new(), Vec::new(), recents);
        pages
    }

    #[test]
    fn play_and_pause_work_on_every_page() {
        let toggles = |pages: &mut Pages, route, page| {
            assert_eq!(
                pages.press(Function::VolumeMute, route),
                Outcome::Music(Press::TogglePlayPause),
                "{page}"
            );
        };
        toggles(&mut Pages::new(), false, "the main menu");
        let mut pages = Pages::new();
        pages.press(Function::Select, false);
        assert_eq!(pages.page(), Page::Playlists);
        toggles(&mut pages, false, "the playlists");
        let mut pages = on_places(&["Shell"]);
        toggles(&mut pages, false, "the places");
        pages.set_notice(Some(Notice::Finding("Shell".into())));
        toggles(&mut pages, false, "a notice");
        let mut pages = on_navigation();
        pages.press(Function::Back, true);
        assert_eq!(pages.page(), Page::ConfirmEnd);
        toggles(&mut pages, true, "the end confirmation");
        assert_eq!(pages.page(), Page::ConfirmEnd, "and the page stays");
    }

    #[test]
    fn places_presses_reach_the_places_and_leaving_them_opens_the_menu() {
        let mut pages = on_places(&["Shell", "Cafe"]);
        assert_eq!(pages.press(Function::Select, false), Outcome::Redraw);
        assert_eq!(pages.press(Function::Next, false), Outcome::Redraw);
        assert_eq!(pages.press(Function::Select, false), Outcome::Place(1));
        assert_eq!(pages.place(), 1);
        assert_eq!(pages.page(), Page::Navigation);
        assert_eq!(pages.press(Function::Back, false), Outcome::Redraw);
        assert_eq!(pages.page(), Page::Navigation, "out of the list only");
        assert_eq!(pages.press(Function::Back, false), Outcome::Redraw);
        assert_eq!(
            (pages.page(), pages.selected),
            (Page::Menu, Item::Navigation)
        );
    }

    #[test]
    fn a_notice_covers_the_places_until_back_or_a_route() {
        let mut pages = on_places(&["Shell"]);
        let places = pages.screen(&track(), None, 1);
        let notice = Notice::Finding("Shell".into());
        pages.set_notice(Some(notice.clone()));
        assert_eq!(pages.screen(&track(), None, 1), notice.screen(1));
        for function in [Function::Next, Function::Select] {
            assert_eq!(pages.press(function, false), Outcome::Nothing);
        }
        let r = route();
        assert_eq!(
            pages.screen(&track(), Some(&r), 1),
            navigation::screen(&r, true, 1),
            "the route shows over the notice"
        );
        assert_eq!(
            pages.press(Function::Back, false),
            Outcome::Navigation(navigation::Press::End),
            "back calls off the route being found"
        );
        assert_eq!(pages.page(), Page::Navigation, "back to the places");
        assert_eq!(pages.screen(&track(), None, 1), places);
        // A problem has nothing to call off: back only puts it away.
        pages.set_notice(Some(Notice::Problem("No route".into(), "found".into())));
        assert_eq!(pages.press(Function::Back, false), Outcome::Redraw);
        assert_eq!(pages.screen(&track(), None, 1), places);
        pages.set_notice(Some(notice));
        assert_eq!(pages.press(Function::Menu, false), Outcome::Redraw);
        assert_eq!(pages.page(), Page::Menu);
    }

    #[test]
    fn without_places_the_page_says_no_route() {
        let mut pages = on_places(&[]);
        assert_eq!(pages.press(Function::Select, false), Outcome::Nothing);
        assert_eq!(pages.screen(&track(), None, 0), navigation::idle_screen(0));
    }

    #[test]
    fn a_route_that_ended_under_the_confirmation_leaves_it() {
        let mut pages = on_places(&["Shell"]);
        pages.press(Function::Back, true);
        assert_eq!(pages.page(), Page::ConfirmEnd);
        // Starting the next route from there must show it, not "End?".
        assert_eq!(pages.press(Function::Select, false), Outcome::Redraw);
        assert_eq!(pages.press(Function::Select, false), Outcome::Place(0));
        assert_eq!(pages.page(), Page::Navigation);
    }

    #[test]
    fn a_route_that_ended_by_itself_takes_the_confirmation_along() {
        let mut pages = on_navigation();
        pages.press(Function::Back, true);
        assert_eq!(pages.page(), Page::ConfirmEnd);
        pages.route_ended();
        // The next route, started from the phone, shows as itself.
        let r = route();
        assert_eq!(
            pages.screen(&track(), Some(&r), 1),
            navigation::screen(&r, true, 1)
        );
        // And nowhere else does a route ending move the page.
        let mut pages = Pages::new();
        pages.route_ended();
        assert_eq!(pages.page(), Page::Menu);
    }

    #[test]
    fn navigation_pages_draw_by_route() {
        let mut pages = on_navigation();
        let r = route();
        assert_eq!(
            pages.screen(&track(), Some(&r), 1),
            navigation::screen(&r, true, 1)
        );
        assert_eq!(pages.screen(&track(), None, 1), navigation::idle_screen(1));
        pages.press(Function::Back, true);
        assert_eq!(
            pages.screen(&track(), Some(&r), 1),
            navigation::confirm_end_screen(1)
        );
    }
}
