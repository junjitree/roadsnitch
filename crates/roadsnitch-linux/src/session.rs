//! Runs the shared dash conversation (`roadsnitch_proto::session`) over
//! BlueZ, and reads the dash's vehicle information.

use std::collections::HashMap;
use std::pin::Pin;

use bluer::Address;
use futures::Stream;
use roadsnitch_proto::gatt::vehicle;
use roadsnitch_proto::screen::capability;
use roadsnitch_proto::security::{KeyExchange, SessionKey};
use roadsnitch_proto::session::{Answer, Ready, Session, Step};

use crate::link::{Link, next_reply};
use crate::{Result, hex, keystore};

pub type Notifications = Pin<Box<dyn Stream<Item = Vec<u8>>>>;

/// Run the secure exchange on a dash with an empty key slot and save the key.
pub async fn pair(link: &Link, addr: Address) -> Result<()> {
    let run = Run {
        link,
        addr,
        pairing: true,
        colors: false,
    };
    run.converse(None).await?;
    Ok(())
}

/// Reconnect to a dash we paired with before and set it up. Returns what the
/// dash can show and the notifications turned on, by characteristic.
pub async fn resume(
    link: &Link,
    addr: Address,
    colors: bool,
) -> Result<(Ready, HashMap<u128, Notifications>)> {
    let key = keystore::load(addr)?.ok_or("no saved key for this dash: run `pair` first")?;
    let run = Run {
        link,
        addr,
        pairing: false,
        colors,
    };
    run.converse(Some(key))
        .await?
        .ok_or_else(|| "setup ended early".into())
}

struct Run<'a> {
    link: &'a Link,
    addr: Address,
    /// Pair, and stop once the key is accepted. Otherwise only the saved key
    /// will do, and setup follows.
    pairing: bool,
    colors: bool,
}

impl Run<'_> {
    /// Returns `None` if it was only to pair.
    async fn converse(
        &self,
        saved: Option<SessionKey>,
    ) -> Result<Option<(Ready, HashMap<u128, Notifications>)>> {
        let link = self.link;
        let mut notifications: HashMap<u128, Notifications> = HashMap::new();
        let (mut session, mut step) = Session::new(saved, None, self.colors);
        loop {
            let value;
            let answer = match step {
                Step::Read(uuid) => match link.read(uuid).await {
                    Ok(read) => {
                        value = read;
                        Answer::Value(&value)
                    }
                    Err(e) => {
                        println!("  read failed: {e}");
                        Answer::Failed
                    }
                },
                Step::Write(uuid, write) => {
                    link.write(uuid, &write).await?;
                    Answer::Done
                }
                Step::Subscribe(uuid) => {
                    notifications.insert(uuid, Box::pin(link.notify(uuid).await?));
                    Answer::Done
                }
                Step::Ask(uuid, write) => {
                    link.write(uuid, &write).await?;
                    let replies = notifications.get_mut(&uuid).ok_or("not subscribed")?;
                    match next_reply(replies).await {
                        Some(reply) => {
                            println!("    answer {}", hex(&reply));
                            value = reply;
                            Answer::Value(&value)
                        }
                        None => {
                            println!("    no answer within timeout");
                            Answer::Failed
                        }
                    }
                }
                Step::MakeKeys if self.pairing => {
                    println!("generating RSA key pair …");
                    Answer::Keys(KeyExchange::new(&mut rand::rng())?)
                }
                Step::MakeKeys => {
                    return Err("the dash holds no key (was it reset?): run `pair` again".into());
                }
                Step::Save(key) => {
                    let path = keystore::save(self.addr, &key)?;
                    println!("session key received (CRC ok), saved to {}", path.display());
                    Answer::Done
                }
                Step::Secured => {
                    println!("the dash accepted our key");
                    if self.pairing {
                        return Ok(None);
                    }
                    Answer::Done
                }
                Step::Ready(ready) => {
                    if ready.refused + ready.unanswered > 0 {
                        println!(
                            "warning: {} assignment(s) refused, {} unanswered; \
                             buttons may not all report",
                            ready.refused, ready.unanswered
                        );
                    }
                    return Ok(Some((ready, notifications)));
                }
            };
            step = session.answer(&mut rand::rng(), answer)?;
        }
    }
}

/// Read and print the Vehicle Information characteristics.
pub async fn vehicle_info(link: &Link) -> Result<()> {
    for (name, uuid) in [
        ("series code", vehicle::SERIES_CODE),
        ("vehicle type", vehicle::VEHICLE_TYPE),
        ("display capability", vehicle::DISPLAY_CAPABILITY),
        ("switch type", vehicle::SWITCH_TYPE),
        ("category ID", vehicle::CATEGORY_ID),
        ("destination ID", vehicle::DESTINATION_ID),
    ] {
        if !link.has(uuid) {
            println!("{name}: not present");
            continue;
        }
        match link.read(uuid).await {
            Ok(v) => {
                println!("{name}: {} {:?}", hex(&v), String::from_utf8_lossy(&v));
                if let (vehicle::DISPLAY_CAPABILITY, Some(c)) = (uuid, v.first()) {
                    println!(
                        "capabilities: indicators={} popups={} screens={}",
                        c & capability::INDICATOR != 0,
                        c & capability::POPUP != 0,
                        c & capability::SCREEN != 0
                    );
                }
            }
            Err(e) => println!("{name}: read failed: {e}"),
        }
    }
    Ok(())
}
