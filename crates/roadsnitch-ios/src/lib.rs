//! C interface the iPhone app links against. Its declarations are mirrored by
//! hand in `ios/Roadsnitch/roadsnitch.h`; the tests check the header's
//! numbered values against this file, so change both together.
//!
//! Ownership: every `RsBytes` / `RsBytesList` returned here is owned by the
//! caller and must be released with its `_free` function exactly once. Input
//! pointers are borrowed for the call only; a null pointer with length 0 is
//! an empty buffer.

use core::ffi::{CStr, c_char};
use core::ptr;

use roadsnitch_features::music::{self, Press, Track};
use roadsnitch_features::navigation::{self, Guidance, Maneuver, Notice, Remaining, Side};
use roadsnitch_features::pages::{Outcome, Page, Pages};
use roadsnitch_features::places::Shortcut;
use roadsnitch_features::weather::{Forecast, Reading, Sky};
use roadsnitch_proto::assignment;
use roadsnitch_proto::gatt;
use roadsnitch_proto::inbound::{self, Function};
use roadsnitch_proto::screen::{self, ScreenIds, capability};
use roadsnitch_proto::security::{self, KeyExchange, SessionKey};

/// An owned byte buffer handed to Swift.
#[repr(C)]
pub struct RsBytes {
    ptr: *mut u8,
    len: usize,
}

impl RsBytes {
    const EMPTY: RsBytes = RsBytes {
        ptr: ptr::null_mut(),
        len: 0,
    };

    fn new(bytes: Vec<u8>) -> Self {
        if bytes.is_empty() {
            return Self::EMPTY;
        }
        let boxed = bytes.into_boxed_slice();
        let len = boxed.len();
        RsBytes {
            ptr: Box::into_raw(boxed).cast(),
            len,
        }
    }
}

/// An owned list of byte buffers handed to Swift.
#[repr(C)]
pub struct RsBytesList {
    items: *mut RsBytes,
    len: usize,
}

impl RsBytesList {
    fn new(list: Vec<Vec<u8>>) -> Self {
        let items: Box<[RsBytes]> = list.into_iter().map(RsBytes::new).collect();
        let len = items.len();
        RsBytesList {
            items: Box::into_raw(items).cast(),
            len,
        }
    }
}

/// Release a buffer returned by this library.
///
/// # Safety
/// `bytes` must come from this library and not have been freed before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_bytes_free(bytes: RsBytes) {
    if !bytes.ptr.is_null() {
        // SAFETY: built by `RsBytes::new` from a boxed slice of this length.
        drop(unsafe { Box::from_raw(ptr::slice_from_raw_parts_mut(bytes.ptr, bytes.len)) });
    }
}

/// Release a list returned by this library, with every buffer in it.
///
/// # Safety
/// `list` must come from this library and not have been freed before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_bytes_list_free(list: RsBytesList) {
    // No list of this library's has a null pointer, but a zeroed one does,
    // and the app frees whatever it holds.
    if list.items.is_null() {
        return;
    }
    // SAFETY: built by `RsBytesList::new` from a boxed slice of this length.
    let items = unsafe { Box::from_raw(ptr::slice_from_raw_parts_mut(list.items, list.len)) };
    for bytes in items {
        // SAFETY: each item is an `RsBytes` this library built, freed once here.
        unsafe { roadsnitch_bytes_free(bytes) };
    }
}

/// Borrow an input buffer.
///
/// # Safety
/// `data` must be null with `len` 0, or valid for reads of `len` bytes for
/// the duration of the call.
unsafe fn input<'a>(data: *const u8, len: usize) -> &'a [u8] {
    if data.is_null() || len == 0 {
        &[]
    } else {
        // SAFETY: guaranteed by the caller as documented above.
        unsafe { core::slice::from_raw_parts(data, len) }
    }
}

/// Write an error description for the caller's log, if it asked for one.
///
/// # Safety
/// `error_out` must be null or valid for writing one `RsBytes`.
unsafe fn report(error_out: *mut RsBytes, error: impl core::fmt::Display) {
    if !error_out.is_null() {
        // SAFETY: guaranteed by the caller as documented above.
        unsafe { error_out.write(RsBytes::new(error.to_string().into_bytes())) };
    }
}

/// This library's version as a NUL-terminated string with static lifetime.
/// The caller must not free it.
#[unsafe(no_mangle)]
pub extern "C" fn roadsnitch_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()
}

// --- GATT -----------------------------------------------------------------

/// The services and characteristics the app uses, numbered as `RsUuid` in
/// the header.
const UUIDS: [(&str, u128); 9] = [
    ("RS_UUID_SECURITY_SERVICE", gatt::security::SERVICE),
    (
        "RS_UUID_SECURITY_CONTROL_POINT",
        gatt::security::CONTROL_POINT,
    ),
    ("RS_UUID_SECURITY_DATA_SOURCE", gatt::security::DATA_SOURCE),
    ("RS_UUID_SECURITY_STATUS", gatt::security::STATUS),
    ("RS_UUID_ASSIGNMENT_CONTROL", gatt::assignment::CONTROL),
    (
        "RS_UUID_DISPLAY_CAPABILITY",
        gatt::vehicle::DISPLAY_CAPABILITY,
    ),
    ("RS_UUID_DATA_CONTROL_POINT", gatt::data::CONTROL_POINT),
    ("RS_UUID_FUNCTION_SOURCE", gatt::data::FUNCTION_SOURCE),
    ("RS_UUID_VEHICLE_SERVICE", gatt::vehicle::SERVICE),
];

/// Write the 16 big-endian bytes of UUID `which` (an `RsUuid`) to `out`.
/// Returns false, writing nothing, for an unknown `which`.
///
/// # Safety
/// `out` must be valid for writing 16 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_uuid(which: u32, out: *mut u8) -> bool {
    let Some((_, uuid)) = UUIDS.get(which as usize) else {
        return false;
    };
    // SAFETY: guaranteed by the caller as documented above.
    unsafe { ptr::copy_nonoverlapping(uuid.to_be_bytes().as_ptr(), out, 16) };
    true
}

// --- Security ---------------------------------------------------------------

/// An RSA key pair for one secure exchange with the dash.
pub struct RsKeyExchange(KeyExchange);

/// Generate a key pair (slow: RSA key generation). Returns null on failure,
/// describing it in `error_out`. Free with `roadsnitch_kx_free`.
///
/// # Safety
/// `error_out` must be null or valid for writing one `RsBytes`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_kx_new(error_out: *mut RsBytes) -> *mut RsKeyExchange {
    match KeyExchange::new(&mut rand::rng()) {
        Ok(kx) => Box::into_raw(Box::new(RsKeyExchange(kx))),
        Err(e) => {
            // SAFETY: forwarded from this function's contract.
            unsafe { report(error_out, e) };
            ptr::null_mut()
        }
    }
}

/// Release a key pair from `roadsnitch_kx_new`.
///
/// # Safety
/// `kx` must be null or come from `roadsnitch_kx_new`, not freed before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_kx_free(kx: *mut RsKeyExchange) {
    if !kx.is_null() {
        // SAFETY: guaranteed by the caller as documented above.
        drop(unsafe { Box::from_raw(kx) });
    }
}

/// The bytes to write to the Security ControlPoint to start pairing.
///
/// # Safety
/// `kx` must be a live pointer from `roadsnitch_kx_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_kx_request(kx: *const RsKeyExchange) -> RsBytes {
    // SAFETY: guaranteed by the caller as documented above.
    let kx = unsafe { &*kx };
    RsBytes::new(kx.0.request())
}

/// Decode the DataSource reply into the 16-byte session key, written to
/// `key_out`. Returns false on failure, describing it in `error_out`.
///
/// # Safety
/// `kx` must be live; `response` as for any input buffer; `key_out` valid
/// for writing 16 bytes; `error_out` null or valid for one `RsBytes`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_kx_session_key(
    kx: *const RsKeyExchange,
    response: *const u8,
    response_len: usize,
    key_out: *mut u8,
    error_out: *mut RsBytes,
) -> bool {
    // SAFETY: guaranteed by the caller as documented above.
    let (kx, response) = unsafe { (&*kx, input(response, response_len)) };
    match kx.0.session_key(&mut rand::rng(), response) {
        Ok(key) => {
            // SAFETY: guaranteed by the caller as documented above.
            unsafe { ptr::copy_nonoverlapping(key.0.as_ptr(), key_out, key.0.len()) };
            true
        }
        Err(e) => {
            // SAFETY: forwarded from this function's contract.
            unsafe { report(error_out, e) };
            false
        }
    }
}

/// Read a 16-byte session key.
///
/// # Safety
/// `key` must be valid for reading 16 bytes.
unsafe fn session_key(key: *const u8) -> SessionKey {
    let mut bytes = [0u8; 16];
    // SAFETY: guaranteed by the caller as documented above.
    unsafe { ptr::copy_nonoverlapping(key, bytes.as_mut_ptr(), bytes.len()) };
    SessionKey(bytes)
}

/// Whether the Security Status value says the dash's key slot is occupied.
///
/// # Safety
/// `status` as for any input buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_is_secured(status: *const u8, len: usize) -> bool {
    // SAFETY: guaranteed by the caller as documented above.
    security::is_secured(unsafe { input(status, len) })
}

/// The bytes to write to the Security ControlPoint to prove we hold `key`.
///
/// # Safety
/// `key` must be valid for reading 16 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_validation_request(key: *const u8) -> RsBytes {
    // SAFETY: guaranteed by the caller as documented above.
    RsBytes::new(unsafe { session_key(key) }.validation_request())
}

/// Check the DataSource reply to a validation request. On success writes the
/// dash's increment ID to `increment_out` and returns true; otherwise
/// describes the failure in `error_out`.
///
/// # Safety
/// `key` valid for 16 bytes; `reply` as for any input buffer;
/// `increment_out` valid for one `u32`; `error_out` null or valid for one
/// `RsBytes`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_validation_result(
    key: *const u8,
    reply: *const u8,
    reply_len: usize,
    increment_out: *mut u32,
    error_out: *mut RsBytes,
) -> bool {
    // SAFETY: guaranteed by the caller as documented above.
    let (key, reply) = unsafe { (session_key(key), input(reply, reply_len)) };
    match key.validation_result(reply) {
        Ok(increment) => {
            // SAFETY: guaranteed by the caller as documented above.
            unsafe { increment_out.write(increment) };
            true
        }
        Err(e) => {
            // SAFETY: forwarded from this function's contract.
            unsafe { report(error_out, e) };
            false
        }
    }
}

// --- Assignments -----------------------------------------------------------

/// The AssignmentControl setup writes, in order, without the final END.
#[unsafe(no_mangle)]
pub extern "C" fn roadsnitch_assignment_writes(register_colors: bool) -> RsBytesList {
    RsBytesList::new(assignment::setup_writes(register_colors))
}

/// The write that ends the assignments.
#[unsafe(no_mangle)]
pub extern "C" fn roadsnitch_assignment_end() -> RsBytes {
    RsBytes::new(assignment::END.to_vec())
}

/// Read an AssignmentControl notification: 1 if the dash accepted the write,
/// 0 if it refused, -1 if the bytes are not an assignment result.
///
/// # Safety
/// `result` as for any input buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_assignment_result(result: *const u8, len: usize) -> i32 {
    // SAFETY: guaranteed by the caller as documented above.
    match inbound::assignment_result(unsafe { input(result, len) }) {
        Ok(r) => i32::from(r.ok()),
        Err(_) => -1,
    }
}

// --- Screens ---------------------------------------------------------------

/// What the dash shows, kept by the app across connections: the page (music, the main menu,
/// …), the track for the music page, the route for the navigation page, and
/// the screen-command request IDs.
pub struct RsScreens {
    track: Track,
    route: Option<Guidance>,
    pages: Pages,
    ids: ScreenIds,
    /// The dash takes popups, by its display capability.
    popups: bool,
    /// The rider wants a near manoeuvre shown over the other pages.
    turn_popups: bool,
    /// The popup the dash was last sent, under a fixed request ID; `None`
    /// when it shows none.
    popup_shown: Option<Vec<u8>>,
    /// The voice was just turned on or off from the dash: said in a popup
    /// until `roadsnitch_screens_end_voice_notice`.
    voice_said: Option<bool>,
}

impl RsScreens {
    /// The popup the dash should show now, under this request ID: a voice
    /// notice if one is up, else the route's manoeuvre once it is near, on
    /// every page but navigation's own: guidance shows it already, and
    /// "End?" is not covered.
    fn popup(&self, id: u8) -> Option<Vec<u8>> {
        if let (true, Some(voice)) = (self.popups, self.voice_said) {
            return Some(navigation::voice_popup(voice, id));
        }
        if !self.popups
            || !self.turn_popups
            || matches!(self.pages.page(), Page::Navigation | Page::ConfirmEnd)
        {
            return None;
        }
        navigation::popup(self.route.as_ref()?, id)
    }

    /// The current page as it would be drawn, under a fixed request ID: two
    /// of these differ only if a change shows on the dash.
    fn shown(&self) -> Vec<u8> {
        self.pages.screen(&self.track, self.route.as_ref(), 0)
    }

    /// Apply a change and tell whether the current page must be sent again.
    fn change(&mut self, apply: impl FnOnce(&mut Self)) -> bool {
        let before = self.shown();
        apply(self);
        self.shown() != before
    }
}

/// Start on the main menu with an empty, paused track. Free with
/// `roadsnitch_screens_free`.
#[unsafe(no_mangle)]
pub extern "C" fn roadsnitch_screens_new() -> *mut RsScreens {
    Box::into_raw(Box::new(RsScreens {
        track: Track {
            app: String::new(),
            title: String::new(),
            artist: String::new(),
            playing: false,
        },
        route: None,
        pages: Pages::new(),
        ids: ScreenIds::new(),
        popups: false,
        turn_popups: true,
        popup_shown: None,
        voice_said: None,
    }))
}

/// Release state from `roadsnitch_screens_new`.
///
/// # Safety
/// `screens` must be null or come from `roadsnitch_screens_new`, not freed
/// before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_free(screens: *mut RsScreens) {
    if !screens.is_null() {
        // SAFETY: guaranteed by the caller as documented above.
        drop(unsafe { Box::from_raw(screens) });
    }
}

/// Read a C string; invalid UTF-8 is replaced rather than refused, since it
/// only ends up on the dash.
///
/// # Safety
/// `s` must be null or a valid NUL-terminated string.
unsafe fn text(s: *const c_char) -> String {
    if s.is_null() {
        return String::new();
    }
    // SAFETY: guaranteed by the caller as documented above.
    unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned()
}

/// Read a list of C strings, each as `text` reads one.
///
/// # Safety
/// `names` must point to `count` strings, each null or valid and
/// NUL-terminated, or be null with a `count` of 0.
unsafe fn texts(names: *const *const c_char, count: usize) -> Vec<String> {
    if names.is_null() {
        return Vec::new();
    }
    // SAFETY: `names` points to `count` strings, as documented above.
    unsafe { core::slice::from_raw_parts(names, count) }
        .iter()
        // SAFETY: each is null or a valid string, as documented above.
        .map(|name| unsafe { text(*name) })
        .collect()
}

/// Set the track the music page shows. Takes effect on the next screen write.
/// Returns whether the current page changed and must be sent again.
///
/// # Safety
/// `screens` must be live; each string null or valid and NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_set_track(
    screens: *mut RsScreens,
    app: *const c_char,
    title: *const c_char,
    artist: *const c_char,
    playing: bool,
) -> bool {
    // SAFETY: guaranteed by the caller as documented above.
    let screens = unsafe { &mut *screens };
    // SAFETY: forwarded from this function's contract.
    let track = unsafe {
        Track {
            app: text(app),
            title: text(title),
            artist: text(artist),
            playing,
        }
    };
    screens.change(|s| s.track = track)
}

/// Set the playlists the playlists page lists, by name, in order. Returns
/// whether the current page changed and must be sent again.
///
/// # Safety
/// `screens` must be live; `names` must point to `count` strings, each null
/// or valid and NUL-terminated, or be null with a `count` of 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_set_playlists(
    screens: *mut RsScreens,
    names: *const *const c_char,
    count: usize,
) -> bool {
    // SAFETY: guaranteed by the caller as documented above.
    let screens = unsafe { &mut *screens };
    // SAFETY: forwarded from this function's contract.
    let names = unsafe { texts(names, count) };
    screens.change(|s| s.pages.set_playlists(names))
}

/// The index, in the list last given to `roadsnitch_screens_set_playlists`,
/// of the playlist the playlists page shows or last had picked. Read right
/// after an `RS_PRESS_PLAY_PLAYLIST` press it is the playlist asked for;
/// the pick is not kept apart from the page's place, so a later move on
/// that page, or a shorter list, changes it.
///
/// # Safety
/// `screens` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_playlist(screens: *const RsScreens) -> usize {
    // SAFETY: guaranteed by the caller as documented above.
    unsafe { &*screens }.pages.playlist()
}

/// Where a route can be started to from the navigation page while none
/// runs: the shortcuts, each a title ("Home") and its place's name, then
/// the names of the favourite and of the recent places, each in order.
/// Returns whether the current page changed and must be sent again.
///
/// # Safety
/// `screens` must be live. `shortcut_titles` and `shortcut_places` must each
/// point to `shortcut_count` strings, `favorites` to `favorite_count` and
/// `recents` to `recent_count`, each string null or valid and
/// NUL-terminated; a list may be null with a count of 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_set_places(
    screens: *mut RsScreens,
    shortcut_titles: *const *const c_char,
    shortcut_places: *const *const c_char,
    shortcut_count: usize,
    favorites: *const *const c_char,
    favorite_count: usize,
    recents: *const *const c_char,
    recent_count: usize,
) -> bool {
    // SAFETY: guaranteed by the caller as documented above.
    let screens = unsafe { &mut *screens };
    // SAFETY: forwarded from this function's contract.
    let (titles, places, favorites, recents) = unsafe {
        (
            texts(shortcut_titles, shortcut_count),
            texts(shortcut_places, shortcut_count),
            texts(favorites, favorite_count),
            texts(recents, recent_count),
        )
    };
    let shortcuts = titles
        .into_iter()
        .zip(places)
        .map(|(title, place)| Shortcut { title, place })
        .collect();
    screens.change(|s| s.pages.set_places(shortcuts, favorites, recents))
}

/// One hour of weather for `roadsnitch_screens_set_weather`. Every field
/// is an integer, so any bytes the caller passes are a valid value.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RsWeatherHour {
    /// In the rider's unit, rounded.
    pub degrees: i16,
    /// Hours from now; 0 is now.
    pub hours_ahead: u8,
    /// A WMO weather interpretation code, as Open-Meteo gives it.
    pub code: u8,
    /// Not 0 by day.
    pub day: u8,
}

/// The weather an `RS_PRESS_FETCH_WEATHER` press asked for: the place it
/// is for (may be null), the unit, and the hours, soonest first. An hour
/// whose code is not a known one is left out; with no hour left, or a
/// `count` of 0, the page says the weather is unavailable. Returns whether
/// the current page changed and must be sent again.
///
/// # Safety
/// `screens` must be live. `place` must be null or valid and
/// NUL-terminated. `hours` must point to `count` hours, or be null with a
/// `count` of 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_set_weather(
    screens: *mut RsScreens,
    place: *const c_char,
    fahrenheit: bool,
    hours: *const RsWeatherHour,
    count: usize,
) -> bool {
    // SAFETY: guaranteed by the caller as documented above.
    let (screens, place) = unsafe { (&mut *screens, text(place)) };
    let hours = if hours.is_null() {
        &[]
    } else {
        // SAFETY: `hours` points to `count` hours, as documented above.
        unsafe { core::slice::from_raw_parts(hours, count) }
    };
    let readings = hours
        .iter()
        .filter_map(|hour| {
            Some(Reading {
                hours_ahead: hour.hours_ahead,
                degrees: hour.degrees,
                sky: Sky::from_wmo(hour.code, hour.day != 0)?,
            })
        })
        .collect();
    let forecast = Forecast::Known {
        place,
        unit: if fahrenheit { 'F' } else { 'C' },
        readings,
    };
    screens.change(|s| s.pages.set_weather(forecast))
}

/// The index of the place an `RS_PRESS_START_ROUTE` press asked for, in the
/// shortcuts, then the favourites, then the recents last given to
/// `roadsnitch_screens_set_places`, taken as one list.
///
/// # Safety
/// `screens` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_place(screens: *const RsScreens) -> usize {
    // SAFETY: guaranteed by the caller as documented above.
    unsafe { &*screens }.pages.place()
}

/// The navigation page says, while no route runs and in place of the
/// places, that a route to the place of this name is being found. Returns
/// whether the current page changed and must be sent again.
///
/// # Safety
/// `screens` must be live; `place` null or valid and NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_set_finding(
    screens: *mut RsScreens,
    place: *const c_char,
) -> bool {
    // SAFETY: guaranteed by the caller as documented above.
    let screens = unsafe { &mut *screens };
    // SAFETY: forwarded from this function's contract.
    let notice = Notice::Finding(unsafe { text(place) });
    screens.change(|s| s.pages.set_notice(Some(notice)))
}

/// The navigation page says, while no route runs and in place of the
/// places, why a route asked for from the dash did not start: two lines. A
/// null `line1` takes this or the finding notice away. Returns whether the
/// current page changed and must be sent again.
///
/// # Safety
/// `screens` must be live; each string null or valid and NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_set_problem(
    screens: *mut RsScreens,
    line1: *const c_char,
    line2: *const c_char,
) -> bool {
    // SAFETY: guaranteed by the caller as documented above.
    let screens = unsafe { &mut *screens };
    // SAFETY: forwarded from this function's contract.
    let notice = (!line1.is_null()).then(|| unsafe { Notice::Problem(text(line1), text(line2)) });
    screens.change(|s| s.pages.set_notice(notice))
}

/// Whether the directions are spoken, which the guidance screen's right
/// button shows. With `say`, a popup says so too, until
/// `roadsnitch_screens_end_voice_notice`: for a change made from the dash.
/// Returns whether the page must be sent again.
///
/// # Safety
/// `screens` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_set_voice(
    screens: *mut RsScreens,
    on: bool,
    say: bool,
) -> bool {
    // SAFETY: guaranteed by the caller as documented above.
    let screens = unsafe { &mut *screens };
    if say {
        screens.voice_said = Some(on);
    }
    screens.change(|s| s.pages.set_voice(on))
}

/// Takes away the popup that said the voice was turned on or off.
///
/// # Safety
/// `screens` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_end_voice_notice(screens: *mut RsScreens) {
    // SAFETY: guaranteed by the caller as documented above.
    unsafe { &mut *screens }.voice_said = None;
}

/// Whether the main menu offers navigation; it does until set otherwise.
/// Returns whether the page must be sent again.
///
/// # Safety
/// `screens` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_set_navigation(
    screens: *mut RsScreens,
    offered: bool,
) -> bool {
    // SAFETY: guaranteed by the caller as documented above.
    let screens = unsafe { &mut *screens };
    screens.change(|s| s.pages.set_navigation(offered))
}

/// Whether a near manoeuvre shows as a popup over the pages that are not
/// navigation's. On until set otherwise.
///
/// # Safety
/// `screens` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_set_turn_popups(screens: *mut RsScreens, on: bool) {
    // SAFETY: guaranteed by the caller as documented above.
    unsafe { &mut *screens }.turn_popups = on;
}

/// The write that brings the dash's popup up to date: the near manoeuvre,
/// a voice notice, or an empty popup to take the last one away. Empty when
/// the last popup written is already the one wanted: the write is taken as
/// shown, whether or not it reached the dash. Ask after anything that
/// changes the route, the page, the voice notice or the turn-popup switch.
///
/// # Safety
/// `screens` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_popup_write(screens: *mut RsScreens) -> RsBytes {
    // SAFETY: guaranteed by the caller as documented above.
    let screens = unsafe { &mut *screens };
    let wanted = screens.popup(0);
    if wanted == screens.popup_shown {
        return RsBytes::EMPTY;
    }
    let id = screens.ids.take();
    let write = screens.popup(id).unwrap_or_else(|| screen::empty_popup(id));
    screens.popup_shown = wanted;
    RsBytes::new(write)
}

/// The DataCommunication ControlPoint writes that put the current page up on
/// a dash with this display-capability byte, optionally asking the dash to
/// switch to the app's screen. They leave the dash without a popup.
///
/// # Safety
/// `screens` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_setup_writes(
    screens: *mut RsScreens,
    display_capability: u8,
    switch: bool,
) -> RsBytesList {
    // SAFETY: guaranteed by the caller as documented above.
    let RsScreens {
        track,
        route,
        pages,
        ids,
        popups,
        popup_shown,
        ..
    } = unsafe { &mut *screens };
    *popups = display_capability & capability::POPUP != 0;
    *popup_shown = None;
    RsBytesList::new(music::setup_writes_with(
        ids,
        display_capability,
        switch,
        |id| pages.screen(track, route.as_ref(), id),
    ))
}

/// The write that redraws the current page.
///
/// # Safety
/// `screens` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_write(screens: *mut RsScreens) -> RsBytes {
    // SAFETY: guaranteed by the caller as documented above.
    let screens = unsafe { &mut *screens };
    let id = screens.ids.take();
    RsBytes::new(
        screens
            .pages
            .screen(&screens.track, screens.route.as_ref(), id),
    )
}

/// `RsManeuver` values, as listed in the header.
const MANEUVERS: [&str; 13] = [
    "RS_MANEUVER_DEPART",
    "RS_MANEUVER_STRAIGHT",
    "RS_MANEUVER_MERGE",
    "RS_MANEUVER_FERRY",
    "RS_MANEUVER_TURN",
    "RS_MANEUVER_SLIGHT_TURN",
    "RS_MANEUVER_SHARP_TURN",
    "RS_MANEUVER_UTURN",
    "RS_MANEUVER_FORK",
    "RS_MANEUVER_RAMP",
    "RS_MANEUVER_ROUNDABOUT",
    "RS_MANEUVER_ROUNDABOUT_EXIT",
    "RS_MANEUVER_ARRIVE",
];

/// `RsSide` values, as listed in the header.
const SIDES: [(&str, Option<Side>); 3] = [
    ("RS_SIDE_NONE", None),
    ("RS_SIDE_LEFT", Some(Side::Left)),
    ("RS_SIDE_RIGHT", Some(Side::Right)),
];

/// Build a manoeuvre from its header codes; `None` for an unknown code or a
/// manoeuvre that needs a side and got none.
fn maneuver(kind: i32, side: i32, exit: u8) -> Option<Maneuver> {
    let name = MANEUVERS.get(usize::try_from(kind).ok()?)?;
    let side = SIDES.get(usize::try_from(side).ok()?)?.1;
    let sided = |f: fn(Side) -> Maneuver| side.map(f);
    match name.strip_prefix("RS_MANEUVER_")? {
        "DEPART" => Some(Maneuver::Depart),
        "STRAIGHT" => Some(Maneuver::Straight),
        "MERGE" => Some(Maneuver::Merge),
        "FERRY" => Some(Maneuver::Ferry),
        "TURN" => sided(Maneuver::Turn),
        "SLIGHT_TURN" => sided(Maneuver::SlightTurn),
        "SHARP_TURN" => sided(Maneuver::SharpTurn),
        "UTURN" => sided(Maneuver::UTurn),
        "FORK" => sided(Maneuver::Fork),
        "RAMP" => sided(Maneuver::Ramp),
        "ROUNDABOUT" => side.map(|side| Maneuver::Roundabout {
            side,
            exit: (exit != 0).then_some(exit),
        }),
        "ROUNDABOUT_EXIT" => sided(Maneuver::RoundaboutExit),
        "ARRIVE" => Some(Maneuver::Arrive(side)),
        _ => None,
    }
}

/// Set the route's next manoeuvre (an `RsManeuver`, an `RsSide`, and for
/// roundabouts the exit number or 0), the metres to it, the road it leads
/// onto, and the seconds and metres left to the destination (both 0 if
/// unknown). Takes effect on the next screen write, and sets `redraw_out` when
/// the current page changed and must be sent again. Returns false, leaving
/// the route as it was, if the codes name no manoeuvre.
///
/// # Safety
/// `screens` must be live; `road` null or valid and NUL-terminated;
/// `redraw_out` valid for one `bool`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_set_route(
    screens: *mut RsScreens,
    kind: i32,
    side: i32,
    exit: u8,
    distance_m: u32,
    road: *const c_char,
    left_s: u32,
    left_m: u32,
    redraw_out: *mut bool,
) -> bool {
    // SAFETY: guaranteed by the caller as documented above.
    let (screens, redraw_out) = unsafe { (&mut *screens, &mut *redraw_out) };
    *redraw_out = false;
    let Some(maneuver) = maneuver(kind, side, exit) else {
        return false;
    };
    let guidance = Guidance {
        maneuver,
        distance_m,
        // SAFETY: forwarded from this function's contract.
        road: unsafe { text(road) },
        left: (left_s != 0 || left_m != 0).then_some(Remaining {
            seconds: left_s,
            metres: left_m,
        }),
    };
    *redraw_out = screens.change(|s| s.route = Some(guidance));
    true
}

/// No route is running any more. Takes effect on the next screen write.
/// Returns whether the current page changed and must be sent again.
///
/// # Safety
/// `screens` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_clear_route(screens: *mut RsScreens) -> bool {
    // SAFETY: guaranteed by the caller as documented above.
    unsafe { &mut *screens }.change(|s| {
        s.route = None;
        s.pages.route_ended();
    })
}

/// Act on a press on the current page: returns the command to run (an
/// `RsPress`) or -1, and sets `redraw_out` when the page changed and must be
/// sent again (after running the command, if there is one).
///
/// # Safety
/// `screens` must be live; `redraw_out` valid for one `bool`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_screens_press(
    screens: *mut RsScreens,
    function: i32,
    redraw_out: *mut bool,
) -> i32 {
    // SAFETY: guaranteed by the caller as documented above.
    let (screens, redraw_out) = unsafe { (&mut *screens, &mut *redraw_out) };
    *redraw_out = false;
    let Some(f) = u8::try_from(function)
        .ok()
        .and_then(|f| Function::try_from(f).ok())
    else {
        return -1;
    };
    match screens.pages.press(f, screens.route.is_some()) {
        Outcome::Nothing => -1,
        Outcome::Redraw => {
            *redraw_out = true;
            -1
        }
        Outcome::Music(press) => press_code(Command::Music(press)),
        Outcome::Playlist(_) => {
            // Playing one leaves the list for the music page.
            *redraw_out = true;
            press_code(Command::Playlist)
        }
        Outcome::Navigation(press) => {
            // Ending leaves "End?" for the route's page.
            *redraw_out = press == navigation::Press::End;
            press_code(Command::Navigation(press))
        }
        Outcome::Place(_) => press_code(Command::Place),
        Outcome::Weather => {
            // The page says the weather is being fetched.
            *redraw_out = true;
            press_code(Command::Weather)
        }
    }
}

/// `RsFunction` values, as listed in the header: the dash's function IDs.
#[cfg(test)]
const FUNCTIONS: [(&str, Function); 10] = [
    ("RS_FUNCTION_PREVIOUS", Function::Previous),
    ("RS_FUNCTION_NEXT", Function::Next),
    ("RS_FUNCTION_BACK", Function::Back),
    ("RS_FUNCTION_SELECT", Function::Select),
    ("RS_FUNCTION_VOLUME_UP", Function::VolumeUp),
    ("RS_FUNCTION_VOLUME_DOWN", Function::VolumeDown),
    ("RS_FUNCTION_VOLUME_MUTE", Function::VolumeMute),
    ("RS_FUNCTION_MENU", Function::Menu),
    ("RS_FUNCTION_MODE_APP", Function::ModeApp),
    ("RS_FUNCTION_MODE_DASH", Function::ModeDash),
];

/// Read a FunctionNotificationSource notification: the function ID (an
/// `RsFunction`), or -1 if it names no known function.
///
/// # Safety
/// `notification` as for any input buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_function(notification: *const u8, len: usize) -> i32 {
    // SAFETY: guaranteed by the caller as documented above.
    match inbound::button(unsafe { input(notification, len) }) {
        Ok(f) => i32::from(f as u8),
        Err(_) => -1,
    }
}

/// A command from either feature's page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    Music(Press),
    /// Play the playlist `roadsnitch_screens_playlist` names.
    Playlist,
    Navigation(navigation::Press),
    /// Start a route to the place `roadsnitch_screens_place` names.
    Place,
    /// Fetch the weather for `roadsnitch_screens_set_weather`.
    Weather,
}

/// `RsPress` values, as listed in the header. `Press::Menu` is not here: the
/// pages act on it themselves. Volume is one command whichever page asks.
const PRESSES: [(&str, Command); 10] = [
    ("RS_PRESS_VOLUME_UP", Command::Music(Press::VolumeUp)),
    ("RS_PRESS_VOLUME_DOWN", Command::Music(Press::VolumeDown)),
    (
        "RS_PRESS_TOGGLE_PLAY_PAUSE",
        Command::Music(Press::TogglePlayPause),
    ),
    ("RS_PRESS_NEXT_TRACK", Command::Music(Press::NextTrack)),
    (
        "RS_PRESS_TOGGLE_VOICE",
        Command::Navigation(navigation::Press::ToggleVoice),
    ),
    (
        "RS_PRESS_END_ROUTE",
        Command::Navigation(navigation::Press::End),
    ),
    ("RS_PRESS_PLAY_PLAYLIST", Command::Playlist),
    (
        "RS_PRESS_PREVIOUS_TRACK",
        Command::Music(Press::PreviousTrack),
    ),
    ("RS_PRESS_START_ROUTE", Command::Place),
    ("RS_PRESS_FETCH_WEATHER", Command::Weather),
];

fn press_code(command: Command) -> i32 {
    let command = match command {
        Command::Navigation(navigation::Press::VolumeUp) => Command::Music(Press::VolumeUp),
        Command::Navigation(navigation::Press::VolumeDown) => Command::Music(Press::VolumeDown),
        other => other,
    };
    PRESSES
        .iter()
        .position(|(_, c)| *c == command)
        .and_then(|i| i32::try_from(i).ok())
        .unwrap_or(-1)
}

/// Read a DataCommunication ControlPoint receipt into its request ID and
/// status. Returns false if the bytes are not a receipt.
///
/// # Safety
/// `data` as for any input buffer; `id_out` and `status_out` valid for one
/// byte each.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn roadsnitch_receipt(
    data: *const u8,
    len: usize,
    id_out: *mut u8,
    status_out: *mut u8,
) -> bool {
    // SAFETY: guaranteed by the caller as documented above.
    match inbound::receipt(unsafe { input(data, len) }) {
        Ok(r) => {
            // SAFETY: guaranteed by the caller as documented above.
            unsafe {
                id_out.write(r.request_id);
                status_out.write(r.status);
            }
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests;
