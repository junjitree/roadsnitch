//! The TFT conversation: pairing, validation, and the setup that runs
//! before screens are projected (see `docs/protocol.md`).

use bluer::Address;
use roadsnitch_proto::assignment;
use roadsnitch_proto::gatt::{assignment as assign_gatt, security, vehicle};
use roadsnitch_proto::inbound;
use roadsnitch_proto::screen::capability;
use roadsnitch_proto::security::{KeyExchange, SessionKey, is_secured};

use crate::link::{Link, next_reply};
use crate::{Result, hex, keystore};

/// Run the secure exchange on a dash with an empty key slot and save the key.
pub async fn pair(link: &Link, addr: Address) -> Result<()> {
    let status = link.read(security::STATUS).await?;
    if is_secured(&status) {
        return Err("the dash already holds a key for another device: \
             use General → \"Reset Bluetooth pairing\" on the dash, then retry"
            .into());
    }
    println!("generating RSA key pair …");
    let kx = KeyExchange::new(&mut rand::rng())?;
    link.write(security::CONTROL_POINT, &kx.request()).await?;
    let response = link.read(security::DATA_SOURCE).await?;
    let key = kx.session_key(&mut rand::rng(), &response)?;
    println!("session key received (CRC ok)");
    let increment = validate(link, &key).await?;
    let path = keystore::save(addr, &key)?;
    println!(
        "validated (increment ID {increment}); key saved to {}",
        path.display()
    );
    Ok(())
}

/// Prove we hold the key the dash has. Returns the TFT's increment ID.
pub async fn validate(link: &Link, key: &SessionKey) -> Result<u32> {
    link.write(security::CONTROL_POINT, &key.validation_request())
        .await?;
    let reply = link.read(security::DATA_SOURCE).await?;
    Ok(key.validation_result(&reply)?)
}

/// Reconnect to a dash we paired with before.
pub async fn resume(link: &Link, addr: Address) -> Result<()> {
    let status = link.read(security::STATUS).await?;
    let key = keystore::load(addr)?.ok_or("no saved key for this dash: run `pair` first")?;
    if !is_secured(&status) {
        return Err("the dash holds no key (was it reset?): run `pair` again".into());
    }
    let increment = validate(link, &key).await?;
    println!("validated saved key (increment ID {increment})");
    Ok(())
}

/// Read and print the Vehicle Information characteristics. Returns the
/// display capability byte, if the dash has one.
pub async fn vehicle_info(link: &Link) -> Result<Option<u8>> {
    let mut capability = None;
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
                if uuid == vehicle::DISPLAY_CAPABILITY {
                    capability = v.first().copied();
                }
            }
            Err(e) => println!("{name}: read failed: {e}"),
        }
    }
    if let Some(c) = capability {
        println!(
            "capabilities: indicators={} popups={} screens={}",
            c & capability::INDICATOR != 0,
            c & capability::POPUP != 0,
            c & capability::SCREEN != 0
        );
    }
    Ok(capability)
}

/// Claim the buttons, printing the TFT's answer to each write.
pub async fn assign(link: &Link, register_colors: bool) -> Result<()> {
    let mut results = link.notify(assign_gatt::CONTROL).await?;
    let mut failures = 0;
    for write in assignment::setup_writes(register_colors) {
        link.write(assign_gatt::CONTROL, &write).await?;
        match next_reply(&mut results).await {
            Some(raw) => match inbound::assignment_result(&raw) {
                Ok(r) if r.ok() => println!("    ok (status {})", r.status),
                Ok(r) => {
                    failures += 1;
                    println!("    FAILED {r:?}");
                }
                Err(e) => println!("    unreadable result {}: {e}", hex(&raw)),
            },
            None => println!("    no result within timeout"),
        }
    }
    // No reply to wait for: the dash answered nothing on AssignmentControl
    // at the bike.
    link.write(assign_gatt::CONTROL, &assignment::END).await?;
    if failures > 0 {
        println!("warning: {failures} assignment(s) failed; buttons may not all report");
    }
    Ok(())
}
