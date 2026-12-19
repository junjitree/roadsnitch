//! `ams`: the laptop plays the accessory an ESP32 would be. It advertises
//! itself as wanting Apple Media Service, the iPhone connects and pairs, and
//! it then follows now-playing and sends playback commands typed on stdin.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use bluer::adv::{Advertisement, Type};
use bluer::agent::Agent;
use bluer::{Adapter, Address, Uuid};
use futures::StreamExt;
use roadsnitch_ams::{
    EntityUpdate, NowPlaying, RemoteCommand, gatt, request_attribute, supported_commands,
};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::time::sleep;

use crate::Result;
use crate::link::Link;

const LOCAL_NAME: &str = "roadsnitch";
const POLL: Duration = Duration::from_secs(1);
/// After this long connected without AMS visible, ask to pair: iOS may hide
/// the service until the link is encrypted.
const PAIR_AFTER: Duration = Duration::from_secs(5);

const HELP: &str = "commands: p = play/pause, n = next, b = previous, + / - = volume, q = quit";

/// Confirms every pairing request while the command runs, printing the code
/// so it can be checked against the iPhone's. Registered as the default agent
/// because BlueZ sends incoming pairing requests only to that one.
fn agent() -> Agent {
    Agent {
        request_default: true,
        request_confirmation: Some(Box::new(|req| {
            Box::pin(async move {
                println!(
                    "pairing request from {}: code {:06} (should match the iPhone)",
                    req.device, req.passkey
                );
                Ok(())
            })
        })),
        request_authorization: Some(Box::new(|req| {
            Box::pin(async move {
                println!("accepting just-works pairing from {}", req.device);
                Ok(())
            })
        })),
        authorize_service: Some(Box::new(|_| Box::pin(async { Ok(()) }))),
        ..Default::default()
    }
}

pub async fn run() -> Result<()> {
    let session = bluer::Session::new().await?;
    let adapter = session.default_adapter().await?;
    adapter.set_powered(true).await?;
    let was_pairable = adapter.is_pairable().await?;
    adapter.set_pairable(true).await?;
    let _agent = session.register_agent(agent()).await?;
    let _adv = adapter
        .advertise(Advertisement {
            advertisement_type: Type::Peripheral,
            solicit_uuids: [Uuid::from_u128(gatt::SERVICE)].into(),
            local_name: Some(LOCAL_NAME.into()),
            discoverable: Some(true),
            ..Default::default()
        })
        .await?;
    println!(
        "advertising as \"{LOCAL_NAME}\" (soliciting AMS); pairing requests are auto-confirmed \
         until this exits.\nfirst time: on the iPhone, Settings → Bluetooth → tap \"{LOCAL_NAME}\" \
         under Other Devices and accept; once paired it is listed under this computer's name.\n\
         waiting for an iPhone to connect …"
    );

    let result = async {
        let addr = tokio::select! {
            addr = wait_for_ams(&adapter) => addr?,
            _ = tokio::signal::ctrl_c() => return Ok(()),
        };
        let link = Link::connect(&adapter, addr).await?;
        follow(&link).await
    }
    .await;
    // Leave the adapter as open as we found it.
    if !was_pairable {
        adapter.set_pairable(false).await?;
    }
    result
}

/// Wait until a connected device exposes AMS, nudging pairing if it hides it.
async fn wait_for_ams(adapter: &Adapter) -> Result<Address> {
    let ams = Uuid::from_u128(gatt::SERVICE);
    let mut first_seen: Vec<(Address, Instant)> = Vec::new();
    let mut pair_tried = HashSet::new();
    let mut unresolved = HashSet::new();
    loop {
        for addr in adapter.device_addresses().await? {
            let device = adapter.device(addr)?;
            if !device.is_connected().await? {
                continue;
            }
            if !device.is_services_resolved().await? {
                if unresolved.insert(addr) {
                    println!(
                        "{addr} ({}) connected; waiting for its LE services \
                         (they never arrive over a classic-only link)",
                        device.name().await?.unwrap_or_default()
                    );
                }
                continue;
            }
            for service in device.services().await? {
                if service.uuid().await? == ams {
                    println!(
                        "{addr} ({}) offers AMS",
                        device.name().await?.unwrap_or_default()
                    );
                    return Ok(addr);
                }
            }
            let since = match first_seen.iter().find(|(a, _)| *a == addr) {
                Some((_, t)) => *t,
                None => {
                    println!("{addr} connected; no AMS visible yet");
                    first_seen.push((addr, Instant::now()));
                    continue;
                }
            };
            if since.elapsed() > PAIR_AFTER && !device.is_paired().await? && pair_tried.insert(addr)
            {
                println!("{addr}: asking to pair so iOS reveals AMS …");
                if let Err(e) = device.pair().await {
                    println!("{addr}: pairing failed: {e}");
                }
            }
        }
        sleep(POLL).await;
    }
}

fn command_for(line: &str) -> Option<RemoteCommand> {
    Some(match line.trim() {
        "p" => RemoteCommand::TogglePlayPause,
        "n" => RemoteCommand::NextTrack,
        "b" => RemoteCommand::PreviousTrack,
        "+" => RemoteCommand::VolumeUp,
        "-" => RemoteCommand::VolumeDown,
        _ => return None,
    })
}

async fn follow(link: &Link) -> Result<()> {
    // Subscribe to Entity Update notifications before writing to it, or the
    // iPhone answers Invalid State. This is also where iOS asks to pair.
    let mut updates = link.notify(gatt::ENTITY_UPDATE).await?;
    let mut commands = link.notify(gatt::REMOTE_COMMAND).await?;
    for write in NowPlaying::subscriptions() {
        link.write(gatt::ENTITY_UPDATE, &write).await?;
    }
    println!("following now-playing. {HELP}");

    let mut now = NowPlaying::default();
    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            raw = updates.next() => {
                let Some(raw) = raw else {
                    println!("iPhone disconnected");
                    break;
                };
                let update = match EntityUpdate::parse(&raw) {
                    Ok(u) => u,
                    Err(e) => {
                        println!("bad update {}: {e}", crate::hex(&raw));
                        continue;
                    }
                };
                if update.truncated {
                    println!("  (value truncated; fetching the full one)");
                    let request = request_attribute(update.entity, update.attribute);
                    link.write(gatt::ENTITY_ATTRIBUTE, &request).await?;
                    let full = link.read(gatt::ENTITY_ATTRIBUTE).await?;
                    println!("  full value: {}", String::from_utf8_lossy(&full));
                }
                if now.apply(&update) {
                    print_now(&now);
                }
            }
            raw = commands.next() => {
                let Some(raw) = raw else { continue };
                let supported: Vec<_> = supported_commands(&raw).collect();
                println!("player supports: {supported:?}");
            }
            line = stdin.next_line() => {
                let Some(line) = line? else { break };
                if line.trim() == "q" {
                    break;
                }
                match command_for(&line) {
                    Some(c) => {
                        println!("→ {c:?}");
                        if let Err(e) = link.write(gatt::REMOTE_COMMAND, &c.encode()).await {
                            println!("  command failed: {e}");
                        }
                    }
                    None => println!("{HELP}"),
                }
            }
        }
    }
    Ok(())
}

fn print_now(now: &NowPlaying) {
    println!(
        "{} {} — {} · {} ({}) @ {:.0}s",
        if now.playing() { "▶" } else { "⏸" },
        if now.app.is_empty() { "?" } else { &now.app },
        now.title,
        now.artist,
        now.album,
        now.playback.elapsed
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stdin_keys() {
        assert_eq!(command_for("p\n"), Some(RemoteCommand::TogglePlayPause));
        assert_eq!(command_for(" n "), Some(RemoteCommand::NextTrack));
        assert_eq!(command_for("b"), Some(RemoteCommand::PreviousTrack));
        assert_eq!(command_for("x"), None);
    }
}
