//! BlueZ plumbing: connect to the dash and find its characteristics.

use std::collections::HashMap;
use std::time::Duration;

use bluer::gatt::WriteOp;
use bluer::gatt::remote::{Characteristic, CharacteristicWriteRequest};
use bluer::{Adapter, AdapterEvent, Address, Device, Uuid};
use futures::{Stream, StreamExt};
use tokio::time::{sleep, timeout};

use crate::{Result, hex};

/// How long to wait for BlueZ to finish service discovery after connecting.
const SERVICES_TIMEOUT: Duration = Duration::from_secs(15);
const SERVICES_POLL: Duration = Duration::from_millis(200);
/// How long to scan for the dash when BlueZ does not know it.
const FIND_TIMEOUT: Duration = Duration::from_secs(30);
/// How long to wait for the TFT to answer a write with a notification.
pub const REPLY_TIMEOUT: Duration = Duration::from_secs(3);

pub async fn adapter() -> Result<Adapter> {
    let session = bluer::Session::new().await?;
    let adapter = session.default_adapter().await?;
    adapter.set_powered(true).await?;
    Ok(adapter)
}

/// A connected dash and every characteristic it exposes, by UUID.
pub struct Link {
    pub device: Device,
    chars: HashMap<Uuid, Characteristic>,
}

impl Link {
    pub async fn connect(adapter: &Adapter, addr: Address) -> Result<Self> {
        // BlueZ forgets an unpaired device soon after a scan ends, so scan
        // until it is seen, and keep scanning until connected.
        let mut scan = None;
        if !adapter.device_addresses().await?.contains(&addr) {
            println!("scanning for {addr} …");
            let mut events = adapter.discover_devices().await?;
            timeout(FIND_TIMEOUT, async {
                while let Some(event) = events.next().await {
                    if matches!(event, AdapterEvent::DeviceAdded(a) if a == addr) {
                        break;
                    }
                }
            })
            .await
            .map_err(|_| {
                format!(
                    "{addr} not seen in {}s; is the dash on?",
                    FIND_TIMEOUT.as_secs()
                )
            })?;
            scan = Some(events);
        }
        let device = adapter.device(addr)?;
        if !device.is_connected().await? {
            println!("connecting to {addr} …");
            device.connect().await?;
        }
        drop(scan);
        timeout(SERVICES_TIMEOUT, async {
            while !device.is_services_resolved().await.unwrap_or(false) {
                sleep(SERVICES_POLL).await;
            }
        })
        .await
        .map_err(|_| "timed out waiting for GATT service discovery")?;

        let mut chars = HashMap::new();
        for service in device.services().await? {
            for c in service.characteristics().await? {
                chars.insert(c.uuid().await?, c);
            }
        }
        println!(
            "connected; paired={} services resolved, {} characteristics",
            device.is_paired().await?,
            chars.len()
        );
        Ok(Self { device, chars })
    }

    fn char(&self, uuid: u128) -> Result<&Characteristic> {
        let uuid = Uuid::from_u128(uuid);
        self.chars
            .get(&uuid)
            .ok_or_else(|| format!("dash has no characteristic {uuid}").into())
    }

    pub fn has(&self, uuid: u128) -> bool {
        self.chars.contains_key(&Uuid::from_u128(uuid))
    }

    pub async fn read(&self, uuid: u128) -> Result<Vec<u8>> {
        let value = self.char(uuid)?.read().await?;
        println!("  read  {} ← {}", short(uuid), hex(&value));
        Ok(value)
    }

    /// Write without response (an ATT command) whenever the characteristic
    /// allows it. The dash answers a write request there
    /// with "write not permitted" (seen on AssignmentControl).
    pub async fn write(&self, uuid: u128, value: &[u8]) -> Result<()> {
        let c = self.char(uuid)?;
        let op_type = if c.flags().await?.write_without_response {
            WriteOp::Command
        } else {
            WriteOp::Request
        };
        println!("  write {} ({op_type:?}) → {}", short(uuid), hex(value));
        let req = CharacteristicWriteRequest {
            op_type,
            ..Default::default()
        };
        c.write_ext(value, &req).await?;
        Ok(())
    }

    pub async fn notify(&self, uuid: u128) -> Result<impl Stream<Item = Vec<u8>> + Unpin + use<>> {
        Ok(Box::pin(self.char(uuid)?.notify().await?))
    }
}

/// Wait for the next notification, or give up after [`REPLY_TIMEOUT`].
pub async fn next_reply(stream: &mut (impl Stream<Item = Vec<u8>> + Unpin)) -> Option<Vec<u8>> {
    timeout(REPLY_TIMEOUT, stream.next()).await.ok().flatten()
}

/// First UUID group, enough to tell characteristics apart in logs.
fn short(uuid: u128) -> String {
    format!("{:08x}", (uuid >> 96) as u32)
}
