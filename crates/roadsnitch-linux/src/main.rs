//! roadsnitch-linux: drive the Honda TFT from a Linux laptop over BlueZ, to
//! prove the bike link before any ESP32 exists. See `docs/plan/04-*.md`.

mod ams;
mod fake_dash;
mod keystore;
mod link;
mod pairing;
mod session;

use std::collections::HashSet;
use std::time::Duration;

use bluer::{AdapterEvent, Address, Uuid};
use futures::StreamExt;
use roadsnitch_features::music::{self, Press, Track};
use roadsnitch_proto::gatt::{NAME_PREFIX, data, security};
use roadsnitch_proto::inbound::{self, Function};
use roadsnitch_proto::screen::{ScreenIds, capability};
use roadsnitch_proto::security::is_secured;

use crate::link::{Link, next_reply};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const DEFAULT_SCAN: Duration = Duration::from_secs(15);

const USAGE: &str = "\
usage: roadsnitch-linux <command> [options]

  scan [--secs N] [--all]   list nearby dashes (or every BLE device with --all)
  info <MAC>                read the dash's vehicle information
  pair <MAC>                run the secure exchange and save the session key
                            (reset Bluetooth pairing on the dash first)
  show <MAC> [track opts]   reconnect, claim buttons, project a music screen,
                            then print button presses until Ctrl-C
       [--no-colors]        skip the colour registration
       [--switch]           ask the dash to switch to the app's screen
  frames [track opts]       print the bytes `show` would send; no Bluetooth
  ams                       act as an AMS accessory for an iPhone: print
                            now-playing, send play/pause/next from stdin
  fake-dash [--listen ADDR] stand in for the dash: the app connects to this
                            computer, and a browser page (default
                            http://127.0.0.1:8770/) draws its screens and
                            sends handlebar presses

track opts: --app NAME --title TEXT --artist TEXT --paused";

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

struct Args {
    rest: Vec<String>,
}

impl Args {
    fn flag(&mut self, name: &str) -> bool {
        let before = self.rest.len();
        self.rest.retain(|a| a != name);
        self.rest.len() != before
    }

    fn value(&mut self, name: &str) -> Result<Option<String>> {
        let Some(i) = self.rest.iter().position(|a| a == name) else {
            return Ok(None);
        };
        if i + 1 >= self.rest.len() {
            return Err(format!("{name} needs a value").into());
        }
        let v = self.rest.remove(i + 1);
        self.rest.remove(i);
        Ok(Some(v))
    }

    fn address(&mut self) -> Result<Address> {
        if self.rest.is_empty() {
            return Err("missing dash MAC address".into());
        }
        Ok(self.rest.remove(0).parse()?)
    }

    fn track(&mut self) -> Result<Track> {
        Ok(Track {
            app: self.value("--app")?.unwrap_or_else(|| "Spotify".into()),
            title: self
                .value("--title")?
                .unwrap_or_else(|| "roadsnitch test".into()),
            artist: self
                .value("--artist")?
                .unwrap_or_else(|| "press a button".into()),
            playing: !self.flag("--paused"),
        })
    }

    fn done(self) -> Result<()> {
        match self.rest.first() {
            None => Ok(()),
            Some(a) => Err(format!("unexpected argument {a}\n\n{USAGE}").into()),
        }
    }
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let mut all: Vec<String> = std::env::args().skip(1).collect();
    if all.is_empty() {
        return Err(USAGE.into());
    }
    let command = all.remove(0);
    let mut args = Args { rest: all };
    match command.as_str() {
        "scan" => {
            let secs = args.value("--secs")?.map(|s| s.parse()).transpose()?;
            let every = args.flag("--all");
            args.done()?;
            scan(secs.map_or(DEFAULT_SCAN, Duration::from_secs), every).await
        }
        "info" => {
            let addr = args.address()?;
            args.done()?;
            let link = Link::connect(&link::adapter().await?, addr).await?;
            let status = link.read(security::STATUS).await?;
            println!(
                "key slot: {}",
                if is_secured(&status) {
                    "occupied"
                } else {
                    "empty"
                }
            );
            session::vehicle_info(&link).await.map(|_| ())
        }
        "pair" => {
            let addr = args.address()?;
            args.done()?;
            let link = Link::connect(&link::adapter().await?, addr).await?;
            session::pair(&link, addr).await
        }
        "show" => {
            let addr = args.address()?;
            let colors = !args.flag("--no-colors");
            let switch = args.flag("--switch");
            let track = args.track()?;
            args.done()?;
            show(addr, track, colors, switch).await
        }
        "ams" => {
            args.done()?;
            ams::run().await
        }
        "fake-dash" => {
            let listen = args
                .value("--listen")?
                .unwrap_or_else(|| fake_dash::DEFAULT_LISTEN.into())
                .parse()?;
            args.done()?;
            fake_dash::run(listen).await
        }
        "frames" => {
            let track = args.track()?;
            args.done()?;
            frames(&track);
            Ok(())
        }
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            Ok(())
        }
        other => Err(format!("unknown command {other}\n\n{USAGE}").into()),
    }
}

async fn scan(duration: Duration, every: bool) -> Result<()> {
    let adapter = link::adapter().await?;
    let dash_service = Uuid::from_u128(security::SERVICE);
    let mut events = adapter.discover_devices().await?;
    let mut seen = HashSet::new();
    println!("scanning for {}s …", duration.as_secs());
    let deadline = tokio::time::sleep(duration);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            event = events.next() => {
                let Some(AdapterEvent::DeviceAdded(addr)) = event else { continue };
                let device = adapter.device(addr)?;
                let uuids = device.uuids().await?.unwrap_or_default();
                let name = device.name().await?.unwrap_or_default();
                let is_dash = uuids.contains(&dash_service) || name.starts_with(NAME_PREFIX);
                if (is_dash || every) && seen.insert(addr) {
                    println!(
                        "{addr}  {name:<24} rssi {:>4}  {}",
                        device.rssi().await?.map_or("?".into(), |r| r.to_string()),
                        if is_dash { "DASH" } else { "" }
                    );
                }
            }
        }
    }
    if seen.is_empty() {
        println!(
            "nothing found; the dash advertises only while on, and after a pairing reset only during \"PROCEEDING\""
        );
    }
    Ok(())
}

fn frames(track: &Track) {
    println!("assignment writes:");
    for w in roadsnitch_proto::assignment::setup_writes(true) {
        println!("  {}", hex(&w));
    }
    println!("  {}", hex(&roadsnitch_proto::assignment::END));
    println!("screen writes (all capabilities):");
    let all = capability::INDICATOR | capability::POPUP | capability::SCREEN;
    for w in music::setup_writes(&mut ScreenIds::new(), track, all, true) {
        println!("  {}", hex(&w));
    }
}

async fn show(addr: Address, mut track: Track, colors: bool, switch: bool) -> Result<()> {
    let link = Link::connect(&link::adapter().await?, addr).await?;
    session::resume(&link, addr).await?;
    let capability = session::vehicle_info(&link).await?.unwrap_or_else(|| {
        println!("no display capability read; assuming screens only");
        capability::SCREEN
    });

    let mut buttons = link.notify(data::FUNCTION_SOURCE).await?;
    let mut receipts = link.notify(data::CONTROL_POINT).await?;
    session::assign(&link, colors).await?;

    let mut ids = ScreenIds::new();
    for w in music::setup_writes(&mut ids, &track, capability, switch) {
        send_screen(&link, &mut receipts, &w).await?;
    }
    println!("projecting; press handlebar buttons (Ctrl-C to quit)");

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            Some(raw) = buttons.next() => {
                let pressed = inbound::button(&raw);
                println!("button {} → {pressed:?}", hex(&raw));
                match pressed {
                    Ok(Function::ModeApp) => {}
                    Ok(Function::ModeDash) => continue,
                    Ok(f) => {
                        // Show what the app would do; there is no player here.
                        let action = music::press(f);
                        track.artist = format!("{f:?} → {action:?}");
                        if action == Some(Press::TogglePlayPause) {
                            track.playing = !track.playing;
                        }
                    }
                    Err(_) => continue,
                }
                let w = music::screen(&track).encode(ids.take());
                send_screen(&link, &mut receipts, &w).await?;
            }
            Some(raw) = receipts.next() => {
                println!("late receipt {}", hex(&raw));
            }
        }
    }
    link.device.disconnect().await?;
    Ok(())
}

async fn send_screen(
    link: &Link,
    receipts: &mut (impl futures::Stream<Item = Vec<u8>> + Unpin),
    write: &[u8],
) -> Result<()> {
    link.write(data::CONTROL_POINT, write).await?;
    match next_reply(receipts).await {
        Some(raw) => match inbound::receipt(&raw) {
            Ok(r) => println!("    receipt {r:?}"),
            Err(e) => println!("    unreadable receipt {}: {e}", hex(&raw)),
        },
        None => println!("    no receipt within timeout"),
    }
    Ok(())
}
