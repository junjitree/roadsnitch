//! RoadSnitch box: pairs with an iPhone, shows what it plays on the dash, and
//! controls it with the handlebar. The board's B button does it too: short
//! press is play/pause, long press is next.
//! It also logs which notifications arrive. The light blinks until an iPhone is being followed, then stays on.

mod button;
mod dash;
mod gatt;
mod notices;
mod phone;

use std::{
    error::Error,
    sync::mpsc::{self, RecvTimeoutError},
    time::{Duration, Instant},
};

use esp_idf_svc::{
    hal::{
        gpio::{PinDriver, Pull},
        peripherals::Peripherals,
    },
    log::EspLogger,
    sys::link_patches,
};
use roadsnitch_ams::{NowPlaying, RemoteCommand};
use roadsnitch_features::music::{self, Track};

use crate::{
    button::{Button, Press},
    gatt::Client,
    notices::{Notice, Notices},
    phone::{Event, Player},
};

const POLL: Duration = Duration::from_millis(10);
const BLINK: Duration = Duration::from_millis(500);
/// How often to look for a service again; the iPhone may take a moment to
/// offer it.
const RETRY: Duration = Duration::from_secs(2);
/// The only app whose text is logged; other people's messages are not ours.
const MAPS: &str = "com.google.Maps";
/// How long a closed player may take to open after a press.
const OPENING: Duration = Duration::from_secs(20);

fn main() -> Result<(), Box<dyn Error>> {
    link_patches();
    EspLogger::initialize_default();

    let pins = Peripherals::take()?.pins;
    // Both are active low: lit, and pressed, when the pin is low.
    let mut light = PinDriver::output(pins.gpio21)?;
    let boot = PinDriver::input(pins.gpio0, Pull::Up)?;
    let mut button = Button::default();

    let client = Client::take().ok_or("the Bluetooth client is taken")?;
    let events = phone::advertise()?;
    let (tracks, to_draw) = mpsc::channel();
    let (pressed, presses) = mpsc::channel();
    dash::start(to_draw, pressed)?;
    let started = Instant::now();
    let mut player: Option<Player> = None;
    let mut notices: Option<Notices> = None;
    // A paired iPhone that is not fully followed yet, and when to try next.
    let mut waiting: Option<(u16, Instant)> = None;
    // Set by a press with no player open: until when to press play again if
    // one opens paused.
    let mut opening: Option<Instant> = None;

    loop {
        match events.recv_timeout(POLL) {
            Ok(Event::Connected { conn }) => log::info!("iPhone connected ({conn}), pairing"),
            Ok(Event::Secured { conn }) => {
                log::info!("paired");
                player = None;
                notices = None;
                waiting = Some((conn, Instant::now()));
            }
            Ok(Event::PairingFailed(error)) => log::warn!("pairing failed: {error}"),
            Ok(Event::Disconnected(reason)) => {
                log::info!("iPhone disconnected: {reason:?}");
                player = None;
                notices = None;
                waiting = None;
                tracks.send(dash::nothing())?;
            }
            Ok(Event::Notified { handle, value }) => {
                if let Some(player) = &mut player {
                    match player.notified(&client, handle, &value) {
                        Ok(Some(now)) => {
                            log_track(now);
                            tracks.send(track(now))?;
                        }
                        Ok(None) => {}
                        Err(error) => log::warn!("lost an update: {error}"),
                    }
                }
                if let Some(notices) = &mut notices
                    && let Some(notice) = notices.notified(handle, &value)
                {
                    tell(&notice);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("Bluetooth stopped".into()),
        }

        if let Some((conn, at)) = waiting
            && at <= Instant::now()
        {
            waiting = Some((conn, Instant::now() + RETRY));
            if player.is_none() {
                match Player::follow(&client, conn) {
                    Ok(Some(found)) => {
                        log::info!("following the music");
                        player = Some(found);
                    }
                    Ok(None) => log::info!("the iPhone does not offer its music yet"),
                    Err(error) => log::warn!("could not follow the music: {error}"),
                }
            }
            if notices.is_none() {
                match Notices::follow(&client, conn) {
                    Ok(Some(found)) => {
                        log::info!("following notifications");
                        notices = Some(found);
                    }
                    Ok(None) => log::info!("the iPhone does not offer notifications yet"),
                    Err(error) => log::warn!("could not follow notifications: {error}"),
                }
            }
            if player.is_some() && notices.is_some() {
                waiting = None;
            }
        }
        if let Some(notices) = &mut notices {
            notices.ask(&client);
        }

        if let Some(until) = opening
            && let Some(player) = &player
        {
            if until <= Instant::now() {
                log::info!("no player opened");
                opening = None;
            } else if player.open() {
                opening = None;
                if !player.playing() {
                    log::info!("a player opened paused, pressing play again");
                    if let Err(error) = player.send(&client, RemoteCommand::Play) {
                        log::warn!("Play refused: {error}");
                    }
                }
            }
        }

        let press = button.poll(boot.is_low()).map(|press| match press {
            Press::Short => music::Press::TogglePlayPause,
            Press::Long => music::Press::NextTrack,
        });
        let press = press.or_else(|| presses.try_recv().ok().and_then(music::press));
        if let Some(press) = press {
            let closed = player.as_ref().is_some_and(|player| !player.open());
            let command = match press {
                music::Press::TogglePlayPause if closed => {
                    opening = Some(Instant::now() + OPENING);
                    RemoteCommand::Play
                }
                music::Press::TogglePlayPause => RemoteCommand::TogglePlayPause,
                music::Press::NextTrack => RemoteCommand::NextTrack,
                music::Press::PreviousTrack => RemoteCommand::PreviousTrack,
                music::Press::VolumeUp => RemoteCommand::VolumeUp,
                music::Press::VolumeDown => RemoteCommand::VolumeDown,
                // The box has one page so far.
                music::Press::Menu => continue,
            };
            match &player {
                Some(player) => match player.send(&client, command) {
                    Ok(()) => log::info!("sent {command:?}"),
                    Err(error) => log::warn!("{command:?} refused: {error}"),
                },
                None => log::info!("{command:?} not sent: no iPhone"),
            }
        }

        let blink = (started.elapsed().as_millis() / BLINK.as_millis()).is_multiple_of(2);
        light.set_level((!(player.is_some() || blink)).into())?;
    }
}

fn track(now: &NowPlaying) -> Track {
    if now.title.is_empty() {
        return dash::nothing();
    }
    Track {
        app: now.app.clone(),
        title: now.title.clone(),
        artist: now.artist.clone(),
        playing: now.playing(),
    }
}

fn log_track(now: &NowPlaying) {
    log::info!(
        "{} {}: {} - {} ({}) at {:.0}s",
        if now.playing() { "playing" } else { "paused" },
        now.app,
        now.title,
        now.artist,
        now.album,
        now.playback.elapsed
    );
}

fn tell(notice: &Notice) {
    let Notice {
        category,
        change,
        details,
    } = notice;
    if details.app == MAPS {
        log::info!(
            "{change:?} {category:?} from {}: [{}] [{}] [{}]",
            details.app,
            details.title,
            details.subtitle,
            details.message
        );
    } else {
        log::info!(
            "{change:?} {category:?} from {}: {} + {} + {} bytes of text",
            details.app,
            details.title.len(),
            details.subtitle.len(),
            details.message.len()
        );
    }
}
