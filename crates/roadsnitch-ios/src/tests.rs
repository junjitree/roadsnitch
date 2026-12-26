use std::collections::HashMap;
use std::ffi::CString;

use super::*;

const HEADER: &str = include_str!("../../../ios/Roadsnitch/roadsnitch.h");

/// `NAME = value,` lines from the header's enums.
fn header_values() -> HashMap<String, i64> {
    HEADER
        .lines()
        .filter_map(|line| {
            let (name, value) = line.trim().trim_end_matches(',').split_once(" = ")?;
            Some((name.to_string(), value.parse().ok()?))
        })
        .collect()
}

fn take(bytes: RsBytes) -> Vec<u8> {
    let out = if bytes.ptr.is_null() {
        Vec::new()
    } else {
        // SAFETY: a live buffer from this library.
        unsafe { core::slice::from_raw_parts(bytes.ptr, bytes.len) }.to_vec()
    };
    // SAFETY: freed once, here.
    unsafe { roadsnitch_bytes_free(bytes) };
    out
}

fn take_list(list: RsBytesList) -> Vec<Vec<u8>> {
    // SAFETY: a live list from this library.
    let items = unsafe { core::slice::from_raw_parts(list.items, list.len) };
    let out = items
        .iter()
        .map(|b| {
            if b.ptr.is_null() {
                Vec::new()
            } else {
                // SAFETY: a live buffer inside the list.
                unsafe { core::slice::from_raw_parts(b.ptr, b.len) }.to_vec()
            }
        })
        .collect();
    // SAFETY: freed once, here, with its items.
    unsafe { roadsnitch_bytes_list_free(list) };
    out
}

#[test]
fn version_is_a_c_string() {
    // SAFETY: roadsnitch_version returns a static NUL-terminated string.
    let version = unsafe { CStr::from_ptr(roadsnitch_version()) };
    assert_eq!(version.to_str(), Ok(env!("CARGO_PKG_VERSION")));
}

#[test]
fn header_numbers_match_rust() {
    let values = header_values();
    let mut checked = 0;
    for (i, (name, _)) in UUIDS.iter().enumerate() {
        assert_eq!(values.get(*name), Some(&(i as i64)), "{name}");
        checked += 1;
    }
    for (i, (name, _)) in PRESSES.iter().enumerate() {
        assert_eq!(values.get(*name), Some(&(i as i64)), "{name}");
        checked += 1;
    }
    for (i, name) in MANEUVERS.iter().enumerate() {
        assert_eq!(values.get(*name), Some(&(i as i64)), "{name}");
        checked += 1;
    }
    for (i, (name, _)) in SIDES.iter().enumerate() {
        assert_eq!(values.get(*name), Some(&(i as i64)), "{name}");
        checked += 1;
    }
    for (name, function) in FUNCTIONS {
        assert_eq!(values.get(name), Some(&i64::from(function as u8)), "{name}");
        checked += 1;
    }
    // Every numbered header value is one of the above, so none is left
    // unchecked.
    assert_eq!(checked, values.len());
}

#[test]
fn uuids_are_the_dash_s() {
    // As the dash advertises them (`docs/protocol.md`, "Transport"),
    // spelled out here so that a mix-up in `UUIDS` cannot agree with itself.
    let expected: [(&str, u128); 9] = [
        (
            "RS_UUID_SECURITY_SERVICE",
            0x592c1017_9c7b_4a35_aba6_f268592fb8fc,
        ),
        (
            "RS_UUID_SECURITY_CONTROL_POINT",
            0x4fa28b27_6938_48f8_980e_7c7c9acc6c1e,
        ),
        (
            "RS_UUID_SECURITY_DATA_SOURCE",
            0xebb3656f_03a5_44ce_a22c_70cfccf5e247,
        ),
        (
            "RS_UUID_SECURITY_STATUS",
            0xa65b7152_589e_4933_a426_8f729bfad439,
        ),
        (
            "RS_UUID_ASSIGNMENT_CONTROL",
            0x4f5fbe6b_474b_4820_833f_95bfbf525d9f,
        ),
        (
            "RS_UUID_DISPLAY_CAPABILITY",
            0x0ad39e0b_b78d_4252_9917_1aa31a915da7,
        ),
        (
            "RS_UUID_DATA_CONTROL_POINT",
            0xd2e23443_f1ad_4293_a70b_a9fd163f7b00,
        ),
        (
            "RS_UUID_FUNCTION_SOURCE",
            0x6c060578_d1d9_460a_b86f_eb97f01b2227,
        ),
        (
            "RS_UUID_VEHICLE_SERVICE",
            0x4d87b1ea_528b_4798_b002_e2e1442a2e86,
        ),
    ];
    let values = header_values();
    assert_eq!(expected.len(), UUIDS.len());
    for (name, uuid) in expected {
        let which = u32::try_from(values[name]).unwrap();
        let mut out = [0u8; 16];
        // SAFETY: `out` holds 16 bytes.
        assert!(
            unsafe { roadsnitch_uuid(which, out.as_mut_ptr()) },
            "{name}"
        );
        assert_eq!(u128::from_be_bytes(out), uuid, "{name}");
    }
}

#[test]
fn the_security_status_is_read() {
    // SAFETY: the arrays are valid for their lengths.
    unsafe {
        assert!(roadsnitch_is_secured([0x01].as_ptr(), 1));
        assert!(!roadsnitch_is_secured([0x00].as_ptr(), 1));
        assert!(!roadsnitch_is_secured([0x01, 0x01].as_ptr(), 2));
        assert!(!roadsnitch_is_secured(ptr::null(), 0));
    }
}

#[test]
fn a_zeroed_list_is_freed_as_nothing() {
    // SAFETY: nothing to free.
    unsafe {
        roadsnitch_bytes_list_free(RsBytesList {
            items: ptr::null_mut(),
            len: 0,
        });
        roadsnitch_bytes_free(RsBytes::EMPTY);
    }
    assert!(take_list(roadsnitch_assignment_writes(false)) == assignment::setup_writes(false));
}

#[test]
fn uuids_are_big_endian() {
    let mut out = [0u8; 16];
    // SAFETY: `out` holds 16 bytes.
    assert!(unsafe { roadsnitch_uuid(0, out.as_mut_ptr()) });
    assert_eq!(u128::from_be_bytes(out), gatt::security::SERVICE);
    // SAFETY: as above.
    assert!(!unsafe { roadsnitch_uuid(UUIDS.len() as u32, out.as_mut_ptr()) });
}

#[test]
fn assignments_match_proto() {
    assert_eq!(
        take_list(roadsnitch_assignment_writes(true)),
        assignment::setup_writes(true)
    );
    assert_eq!(take(roadsnitch_assignment_end()), assignment::END);
    let accepted = [0x01, 0x01, 0x00, 0x01];
    let refused = [0x01, 0x01, 0x00, 0x02, 0x03];
    // SAFETY: the arrays are valid for their lengths.
    unsafe {
        assert_eq!(roadsnitch_assignment_result(accepted.as_ptr(), 4), 1);
        assert_eq!(roadsnitch_assignment_result(refused.as_ptr(), 5), 0);
        assert_eq!(roadsnitch_assignment_result(ptr::null(), 0), -1);
    }
}

#[test]
fn validation_matches_proto() {
    let key = [7u8; 16];
    // SAFETY: `key` holds 16 bytes.
    let request = take(unsafe { roadsnitch_validation_request(key.as_ptr()) });
    assert_eq!(request, SessionKey(key).validation_request());

    let mut increment = 0;
    let mut error = RsBytes::EMPTY;
    let bad = [0x09];
    // SAFETY: valid buffers and out-pointers.
    let ok = unsafe {
        roadsnitch_validation_result(key.as_ptr(), bad.as_ptr(), 1, &mut increment, &mut error)
    };
    assert!(!ok);
    assert!(!take(error).is_empty(), "a failure is described");
}

#[test]
#[cfg_attr(miri, ignore = "RSA key generation is too slow under Miri")]
fn key_exchange_request_and_rejection() {
    let mut error = RsBytes::EMPTY;
    // SAFETY: `error` is a valid out-pointer.
    let kx = unsafe { roadsnitch_kx_new(&mut error) };
    assert!(!kx.is_null());
    // SAFETY: `kx` is live until freed below.
    let request = take(unsafe { roadsnitch_kx_request(kx) });
    assert_eq!(request.len(), 1 + security::RSA_BITS / 8);
    assert_eq!(request[0], 0x02);

    let rejected = [0x05];
    let mut key = [0u8; 16];
    // SAFETY: live `kx`, valid buffers and out-pointers.
    let ok = unsafe {
        roadsnitch_kx_session_key(kx, rejected.as_ptr(), 1, key.as_mut_ptr(), &mut error)
    };
    assert!(!ok);
    assert!(!take(error).is_empty(), "a failure is described");
    // SAFETY: freed once.
    unsafe { roadsnitch_kx_free(kx) };
}

#[test]
fn screens_match_features() {
    let screens = roadsnitch_screens_new();
    let (app, title, artist) = (
        CString::new("Spotify").unwrap(),
        CString::new("roadsnitch test").unwrap(),
        CString::new("press a button").unwrap(),
    );
    // SAFETY: live `screens`, NUL-terminated strings, valid out-pointer.
    unsafe {
        // The main menu first: open music's list, then now playing.
        for _ in 0..2 {
            let mut redraw = false;
            assert_eq!(roadsnitch_screens_press(screens, 4, &mut redraw), -1);
            assert!(redraw);
        }
        assert!(roadsnitch_screens_set_track(
            screens,
            app.as_ptr(),
            title.as_ptr(),
            artist.as_ptr(),
            true
        ));
        assert!(
            !roadsnitch_screens_set_track(
                screens,
                app.as_ptr(),
                title.as_ptr(),
                artist.as_ptr(),
                true
            ),
            "the same track again shows nothing new"
        );
    }
    let track = Track {
        app: "Spotify".into(),
        title: "roadsnitch test".into(),
        artist: "press a button".into(),
        playing: true,
    };
    let mut ids = ScreenIds::new();
    // SAFETY: live `screens`.
    let setup = take_list(unsafe { roadsnitch_screens_setup_writes(screens, 0x07, false) });
    assert_eq!(setup, music::setup_writes(&mut ids, &track, 0x07, false));
    // The redraw continues the request IDs.
    // SAFETY: live `screens`.
    let redraw = take(unsafe { roadsnitch_screens_write(screens) });
    assert_eq!(redraw, music::screen(&track).encode(ids.take()));
    // SAFETY: freed once.
    unsafe { roadsnitch_screens_free(screens) };
}

#[test]
fn playlists_through_the_c_interface() {
    let screens = roadsnitch_screens_new();
    let names = [c"Road", c"Rain"];
    let pointers = names.map(|n| n.as_ptr());
    let mut redraw = false;
    // SAFETY: live `screens`, as many valid strings as counted, valid
    // out-pointer.
    unsafe {
        assert!(
            !roadsnitch_screens_set_playlists(screens, pointers.as_ptr(), pointers.len()),
            "the main menu is up: the list does not show"
        );
        // Music on the main menu opens the list; down from now playing to
        // the first playlist.
        for f in [4, 2] {
            let mut redraw = false;
            assert_eq!(roadsnitch_screens_press(screens, f, &mut redraw), -1);
            assert!(redraw);
        }
        assert!(
            !roadsnitch_screens_set_playlists(screens, pointers.as_ptr(), pointers.len()),
            "the same list again"
        );
        assert!(
            roadsnitch_screens_set_playlists(screens, pointers.as_ptr(), 1),
            "the count shown changed"
        );
        assert!(roadsnitch_screens_set_playlists(
            screens,
            pointers.as_ptr(),
            pointers.len()
        ));
        // Down to the second, play it.
        assert_eq!(roadsnitch_screens_press(screens, 2, &mut redraw), -1);
        redraw = false;
        assert_eq!(
            roadsnitch_screens_press(screens, 4, &mut redraw),
            press_code(Command::Playlist)
        );
        assert!(redraw, "playing one leaves the list for the music page");
        assert_eq!(roadsnitch_screens_playlist(screens), 1);
        assert!(
            !roadsnitch_screens_set_playlists(screens, core::ptr::null(), 0),
            "the music page is up: the list does not show"
        );
        roadsnitch_screens_free(screens);
    }
}

#[test]
fn presses_and_receipts() {
    let select = [0x04];
    // SAFETY: valid buffer.
    let function = unsafe { roadsnitch_function(select.as_ptr(), 1) };
    assert_eq!(function, 4);

    let screens = roadsnitch_screens_new();
    let mut redraw = false;
    // SAFETY: live `screens`, valid out-pointer.
    let press = unsafe { roadsnitch_screens_press(screens, function, &mut redraw) };
    assert_eq!(press, -1, "select on the main menu opens music's list");
    assert!(redraw);
    // SAFETY: live `screens`, valid out-pointer.
    let press = unsafe { roadsnitch_screens_press(screens, function, &mut redraw) };
    assert_eq!(press, -1, "select on now playing opens the music page");
    assert!(redraw);
    // SAFETY: live `screens`, valid out-pointer.
    let press = unsafe { roadsnitch_screens_press(screens, function, &mut redraw) };
    assert_eq!(press, press_code(Command::Music(Press::NextTrack)));
    assert!(!redraw);
    // SAFETY: as above.
    unsafe {
        assert_eq!(
            roadsnitch_screens_press(screens, 9, &mut redraw),
            -1,
            "mode switch is no press"
        );
        assert_eq!(roadsnitch_screens_press(screens, -1, &mut redraw), -1);
        assert!(!redraw);
        // Menu leaves the music page for its list, and Back the list for
        // the main menu: nothing to run, the page to redraw.
        for f in [8, 3] {
            redraw = false;
            assert_eq!(roadsnitch_screens_press(screens, f, &mut redraw), -1);
            assert!(redraw);
        }
        // On the menu, Back plays nothing.
        assert_eq!(roadsnitch_screens_press(screens, 3, &mut redraw), -1);
        assert!(!redraw);
        roadsnitch_screens_free(screens);
    }

    let receipt = [0x01, 0x05, 0x01];
    let (mut id, mut status) = (0, 0);
    // SAFETY: valid buffer and out-pointers.
    assert!(unsafe { roadsnitch_receipt(receipt.as_ptr(), 3, &mut id, &mut status) });
    assert_eq!((id, status), (5, 1));
    // With the position of an error; and what is no receipt writes nothing.
    let refused = [0x01, 0x06, 0x02, 0x09];
    // SAFETY: valid buffers and out-pointers.
    unsafe {
        assert!(roadsnitch_receipt(
            refused.as_ptr(),
            4,
            &mut id,
            &mut status
        ));
        assert_eq!((id, status), (6, 2));
        assert!(!roadsnitch_receipt(
            refused.as_ptr(),
            2,
            &mut id,
            &mut status
        ));
        assert!(!roadsnitch_receipt(ptr::null(), 0, &mut id, &mut status));
        assert_eq!((id, status), (6, 2));
        // No function by that number, and no notification at all.
        let unknown = [0x63];
        assert_eq!(roadsnitch_function(unknown.as_ptr(), 1), -1);
        assert_eq!(roadsnitch_function(ptr::null(), 0), -1);
        // Every function the header lists is read back as itself.
        for (_, function) in FUNCTIONS {
            let byte = [function as u8];
            assert_eq!(
                roadsnitch_function(byte.as_ptr(), 1),
                i32::from(function as u8)
            );
        }
    }
}

#[test]
fn every_maneuver_code_is_read() {
    let right = 2;
    let all: Vec<_> = (0..MANEUVERS.len() as i32)
        .map(|kind| maneuver(kind, right, 3))
        .collect();
    assert!(all.iter().all(Option::is_some), "{all:?}");
    for (i, a) in all.iter().enumerate() {
        assert!(!all[..i].contains(a), "{a:?} read from two codes");
    }
    assert_eq!(maneuver(4, 0, 0), None, "a turn needs a side");
    assert_eq!(maneuver(12, 0, 0), Some(Maneuver::Arrive(None)));
    assert_eq!(
        maneuver(10, 1, 0),
        Some(Maneuver::Roundabout {
            side: Side::Left,
            exit: None
        })
    );
    assert_eq!(maneuver(MANEUVERS.len() as i32, right, 0), None);
    assert_eq!(maneuver(-1, right, 0), None);
    assert_eq!(maneuver(4, 3, 0), None);
}

#[test]
fn route_through_the_c_interface() {
    let screens = roadsnitch_screens_new();
    let road = CString::new("Main St").unwrap();
    let mut redraw = false;
    let guidance = Guidance {
        maneuver: Maneuver::Turn(Side::Left),
        distance_m: 120,
        road: "Main St".into(),
        left: None,
    };
    // SAFETY: live `screens`, NUL-terminated road, valid out-pointer.
    let set = |metres| unsafe {
        let mut redraw = true;
        let accepted = roadsnitch_screens_set_route(
            screens,
            4,
            1,
            0,
            metres,
            road.as_ptr(),
            0,
            0,
            &mut redraw,
        );
        assert!(accepted);
        redraw
    };
    // SAFETY: live `screens`, NUL-terminated road, valid out-pointer.
    unsafe {
        assert!(!roadsnitch_screens_set_route(
            screens,
            4,
            0,
            0,
            120,
            road.as_ptr(),
            0,
            0,
            &mut redraw
        ));
        assert!(!redraw, "a refused step redraws nothing");
    }
    assert!(!set(120), "the main menu is up: the route does not show");
    // SAFETY: live `screens`, valid out-pointer.
    unsafe {
        // Down to navigation on the main menu, open it.
        for f in [2, 4] {
            assert_eq!(roadsnitch_screens_press(screens, f, &mut redraw), -1);
            assert!(redraw);
        }
    }
    assert!(set(130), "the distance shown changed");
    assert!(!set(130), "the same step again");
    assert!(set(120));
    // SAFETY: live `screens`, valid out-pointer.
    unsafe {
        let shown = take(roadsnitch_screens_write(screens));
        assert_eq!(shown[2..], navigation::screen(&guidance, true, 0)[2..]);
        // With something left of the route, the time leads the header.
        let left = Remaining {
            seconds: 600,
            metres: 5000,
        };
        let step = |screens| {
            let mut redraw = false;
            assert!(roadsnitch_screens_set_route(
                screens,
                4,
                1,
                0,
                120,
                road.as_ptr(),
                left.seconds,
                left.metres,
                &mut redraw
            ));
            take(roadsnitch_screens_write(screens))
        };
        let guidance = Guidance {
            left: Some(left),
            ..guidance.clone()
        };
        assert_eq!(
            step(screens)[2..],
            navigation::screen(&guidance, true, 0)[2..]
        );
        let code = |c| press_code(c);
        assert_eq!(
            roadsnitch_screens_press(screens, 4, &mut redraw),
            code(Command::Navigation(navigation::Press::ToggleVoice))
        );
        assert!(!redraw);
        // The app turns the voice off as asked: the button shows it, and a
        // popup says it until it is taken away.
        assert!(roadsnitch_screens_set_voice(screens, false, true));
        let shown = take(roadsnitch_screens_write(screens));
        assert_eq!(shown[2..], navigation::screen(&guidance, false, 0)[2..]);
        assert!(
            take(roadsnitch_screens_popup_write(screens)).is_empty(),
            "this dash was never said to take popups"
        );
        roadsnitch_screens_end_voice_notice(screens);
        assert!(roadsnitch_screens_set_voice(screens, true, false));
        take(roadsnitch_screens_write(screens));
        assert_eq!(
            roadsnitch_screens_press(screens, 1, &mut redraw),
            code(Command::Music(Press::VolumeUp)),
            "volume is the same command on every page"
        );
        // Back asks, select confirms.
        assert_eq!(roadsnitch_screens_press(screens, 3, &mut redraw), -1);
        assert!(redraw);
        assert_eq!(
            roadsnitch_screens_press(screens, 4, &mut redraw),
            code(Command::Navigation(navigation::Press::End))
        );
        assert!(redraw);
        assert!(roadsnitch_screens_clear_route(screens));
        assert!(!roadsnitch_screens_clear_route(screens), "already cleared");
        let shown = take(roadsnitch_screens_write(screens));
        assert_eq!(shown[2..], navigation::idle_screen(0)[2..]);
        roadsnitch_screens_free(screens);
    }
}

#[test]
fn places_and_notices_through_the_c_interface() {
    use roadsnitch_features::navigation::Notice;
    let screens = roadsnitch_screens_new();
    let strings = |names: &[&str]| -> Vec<CString> {
        names.iter().map(|n| CString::new(*n).unwrap()).collect()
    };
    let pointers = |list: &[CString]| -> Vec<_> { list.iter().map(|n| n.as_ptr()).collect() };
    let (titles, places) = (strings(&["Home"]), strings(&["Maple Court"]));
    let (favorites, recents) = (strings(&["Cafe", "Gym"]), strings(&["Shell"]));
    let (titles, places) = (pointers(&titles), pointers(&places));
    let (favorites, recents) = (pointers(&favorites), pointers(&recents));
    let (line1, line2) = (
        CString::new("No route found").unwrap(),
        CString::new("Gym").unwrap(),
    );
    let mut redraw = false;
    // SAFETY: live `screens`, valid strings and out-pointer.
    unsafe {
        assert!(
            !roadsnitch_screens_set_places(
                screens,
                titles.as_ptr(),
                places.as_ptr(),
                titles.len(),
                favorites.as_ptr(),
                favorites.len(),
                recents.as_ptr(),
                recents.len(),
            ),
            "the main menu is up: the places do not show"
        );
        // Down to navigation on the main menu, open it; down to the
        // favourites, open them, down to "Gym".
        for f in [2, 4, 2, 4, 2] {
            assert_eq!(roadsnitch_screens_press(screens, f, &mut redraw), -1);
            assert!(redraw);
        }
        assert_eq!(
            roadsnitch_screens_press(screens, 4, &mut redraw),
            press_code(Command::Place)
        );
        assert!(!redraw, "the notice the app sets is what redraws");
        assert_eq!(
            roadsnitch_screens_place(screens),
            2,
            "after the shortcut and the first favourite"
        );
        assert!(roadsnitch_screens_set_finding(screens, line2.as_ptr()));
        let shown = take(roadsnitch_screens_write(screens));
        assert_eq!(shown[2..], Notice::Finding("Gym".into()).screen(0)[2..]);
        assert!(roadsnitch_screens_set_problem(
            screens,
            line1.as_ptr(),
            line2.as_ptr()
        ));
        let shown = take(roadsnitch_screens_write(screens));
        assert_eq!(
            shown[2..],
            Notice::Problem("No route found".into(), "Gym".into()).screen(0)[2..]
        );
        assert!(roadsnitch_screens_set_problem(
            screens,
            ptr::null(),
            ptr::null()
        ));
        assert!(
            roadsnitch_screens_set_places(
                screens,
                ptr::null(),
                ptr::null(),
                0,
                ptr::null(),
                0,
                ptr::null(),
                0
            ),
            "no places left: no route"
        );
        let shown = take(roadsnitch_screens_write(screens));
        assert_eq!(shown[2..], navigation::idle_screen(0)[2..]);
        roadsnitch_screens_free(screens);
    }
}

#[test]
fn a_near_manoeuvre_pops_up_off_the_navigation_page() {
    let screens = roadsnitch_screens_new();
    let road = CString::new("Main St").unwrap();
    let guidance = |distance_m| Guidance {
        maneuver: Maneuver::Turn(Side::Left),
        distance_m,
        road: "Main St".into(),
        left: None,
    };
    // SAFETY: live `screens`, NUL-terminated road, valid out-pointer.
    let set = |metres| unsafe {
        let mut redraw = false;
        assert!(roadsnitch_screens_set_route(
            screens,
            4,
            1,
            0,
            metres,
            road.as_ptr(),
            0,
            0,
            &mut redraw
        ));
    };
    // SAFETY: live `screens`.
    let popup = || unsafe { take(roadsnitch_screens_popup_write(screens)) };
    // SAFETY: live `screens`, valid out-pointer.
    unsafe {
        set(120);
        assert!(
            popup().is_empty(),
            "no popups before the dash says it takes them"
        );
        take_list(roadsnitch_screens_setup_writes(screens, 0x04, false));
        assert!(popup().is_empty(), "a dash with screens only");
        take_list(roadsnitch_screens_setup_writes(screens, 0x07, false));
        // Each write takes the next request ID, the page's and the
        // popup's alike.
        let before = take(roadsnitch_screens_write(screens))[1];
        let first = popup();
        assert_eq!(
            first[2..],
            navigation::popup(&guidance(120), 0).unwrap()[2..]
        );
        assert_eq!(first[1], before.wrapping_add(1));
        assert_eq!(
            take(roadsnitch_screens_write(screens))[1],
            before.wrapping_add(2)
        );
        assert!(popup().is_empty(), "already up");
        // The voice turned off from the dash: said over the manoeuvre
        // until it is taken away. From the phone: not said.
        roadsnitch_screens_set_voice(screens, false, true);
        assert_eq!(popup()[2..], navigation::voice_popup(false, 0)[2..]);
        roadsnitch_screens_end_voice_notice(screens);
        assert_eq!(
            popup()[2..],
            navigation::popup(&guidance(120), 0).unwrap()[2..]
        );
        roadsnitch_screens_set_voice(screens, true, false);
        assert!(popup().is_empty(), "a change on the phone is not said");
        set(110);
        assert_eq!(
            popup()[2..],
            navigation::popup(&guidance(110), 0).unwrap()[2..]
        );
        set(5_000);
        assert_eq!(
            popup()[2..],
            screen::empty_popup(0)[2..],
            "the next one is far off"
        );
        assert!(popup().is_empty(), "already down");
        set(110);
        assert!(!popup().is_empty());
        // Down to navigation on the main menu, open it: the page shows the
        // manoeuvre itself.
        let mut redraw = false;
        for f in [2, 4] {
            roadsnitch_screens_press(screens, f, &mut redraw);
        }
        assert_eq!(popup()[2..], screen::empty_popup(0)[2..]);
        // Back to the menu: up again, until the rider turns popups off.
        roadsnitch_screens_press(screens, 8, &mut redraw);
        assert!(!popup().is_empty());
        roadsnitch_screens_set_turn_popups(screens, false);
        assert_eq!(popup()[2..], screen::empty_popup(0)[2..]);
        roadsnitch_screens_set_turn_popups(screens, true);
        assert!(!popup().is_empty());
        // A new connection starts without one: sent again.
        take_list(roadsnitch_screens_setup_writes(screens, 0x07, false));
        assert!(!popup().is_empty());
        roadsnitch_screens_clear_route(screens);
        assert_eq!(popup()[2..], screen::empty_popup(0)[2..]);
        roadsnitch_screens_free(screens);
    }
}

#[test]
fn navigation_leaves_the_menu_through_the_c_interface() {
    let screens = roadsnitch_screens_new();
    let mut redraw = false;
    // SAFETY: live `screens`, valid out-pointer.
    unsafe {
        // Down to navigation on the main menu.
        assert_eq!(roadsnitch_screens_press(screens, 2, &mut redraw), -1);
        let navigation = take(roadsnitch_screens_write(screens));
        assert!(!roadsnitch_screens_set_navigation(screens, true), "as is");
        assert!(roadsnitch_screens_set_navigation(screens, false));
        assert_ne!(take(roadsnitch_screens_write(screens)), navigation);
        roadsnitch_screens_free(screens);
    }
}

#[test]
fn weather_through_the_c_interface() {
    let screens = roadsnitch_screens_new();
    let has = |screen: &[u8], text: &str| screen.windows(text.len()).any(|w| w == text.as_bytes());
    let hours = [
        RsWeatherHour {
            degrees: 31,
            hours_ahead: 0,
            code: 3,
            day: 1,
        },
        // No such code: left out.
        RsWeatherHour {
            degrees: 30,
            hours_ahead: 1,
            code: 4,
            day: 1,
        },
        RsWeatherHour {
            degrees: 27,
            hours_ahead: 2,
            code: 95,
            day: 0,
        },
    ];
    let mut redraw = false;
    // SAFETY: live `screens`, a valid string, as many hours as counted,
    // valid out-pointer.
    unsafe {
        assert!(
            !roadsnitch_screens_set_weather(screens, c"Makati".as_ptr(), false, hours.as_ptr(), 3),
            "the main menu is up: the weather does not show"
        );
        // Down to weather on the main menu, and open it.
        for _ in 0..2 {
            assert_eq!(roadsnitch_screens_press(screens, 2, &mut redraw), -1);
        }
        redraw = false;
        assert_eq!(
            roadsnitch_screens_press(screens, 4, &mut redraw),
            press_code(Command::Weather)
        );
        assert!(redraw, "the page says it is being fetched");
        assert!(has(
            &take(roadsnitch_screens_write(screens)),
            "Fetching weather"
        ));
        assert!(roadsnitch_screens_set_weather(
            screens,
            c"Makati".as_ptr(),
            false,
            hours.as_ptr(),
            hours.len()
        ));
        let now = take(roadsnitch_screens_write(screens));
        assert!(has(&now, "Makati") && has(&now, "Now 31\u{b0}C Cloudy"));
        assert_eq!(roadsnitch_screens_press(screens, 2, &mut redraw), -1);
        assert!(has(
            &take(roadsnitch_screens_write(screens)),
            "+2 h 27\u{b0}C Storm"
        ));
        assert_eq!(
            roadsnitch_screens_press(screens, 2, &mut redraw),
            -1,
            "the hour with no known code is not there"
        );
        assert!(!redraw);
        // Fahrenheit, and no place.
        assert!(roadsnitch_screens_set_weather(
            screens,
            core::ptr::null(),
            true,
            hours.as_ptr(),
            1
        ));
        assert!(has(
            &take(roadsnitch_screens_write(screens)),
            "Now 31\u{b0}F Cloudy"
        ));
        // Nothing to show.
        assert!(roadsnitch_screens_set_weather(
            screens,
            core::ptr::null(),
            false,
            core::ptr::null(),
            0
        ));
        assert!(has(
            &take(roadsnitch_screens_write(screens)),
            "Weather unavailable"
        ));
        roadsnitch_screens_free(screens);
    }
}
