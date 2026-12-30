//! The iPhone's side: being found and paired with, then following what plays
//! and sending playback commands over Apple Media Service (AMS).

use std::sync::mpsc::{self, Receiver};

use esp_idf_svc::sys::{BLE_GAP_EVENT_NOTIFY_RX, ble_gap_security_initiate};
use esp32_nimble::{
    BLEDevice, BLEError,
    enums::{AuthReq, SecurityIOCap},
};
use roadsnitch_ams::{
    EntityUpdate, NowPlaying, PlaybackInfo, RemoteCommand, gatt as ams, request_attribute,
    supported_commands,
};

use crate::gatt::{Characteristic, Client, Error, bytes, find};

const NAME: &str = "RoadSnitch Box";

// Advertising data types (Bluetooth Assigned Numbers, 2.3).
const FLAGS: u8 = 0x01;
const COMPLETE_NAME: u8 = 0x09;
const SOLICIT_128: u8 = 0x15;
/// Findable by anyone, and no classic Bluetooth.
const LE_ONLY_DISCOVERABLE: u8 = 0x06;

pub enum Event {
    Connected { conn: u16 },
    Secured { conn: u16 },
    PairingFailed(BLEError),
    Disconnected(Result<(), BLEError>),
    Notified { handle: u16, value: Vec<u8> },
}

/// Start being visible to the iPhone. What happens arrives on the channel.
pub fn advertise() -> Result<Receiver<Event>, BLEError> {
    let (sender, events) = mpsc::channel();
    let device = BLEDevice::take();
    BLEDevice::set_device_name(NAME)?;
    device
        .security()
        .set_auth(AuthReq::Bond | AuthReq::Sc)
        .set_io_cap(SecurityIOCap::NoInputNoOutput)
        .resolve_rpa();

    // A failed send below means the main loop is gone, with nobody to tell.
    let server = device.get_server();
    let connected = sender.clone();
    server.on_connect(move |_, link| {
        let conn = link.conn_handle();
        let _ = connected.send(Event::Connected { conn });
        // The iPhone shows AMS only to accessories it is paired with.
        // SAFETY: takes only the handle of a connection that is open.
        let code = unsafe { ble_gap_security_initiate(conn) };
        if let Err(error) = BLEError::convert(code as u32) {
            let _ = connected.send(Event::PairingFailed(error));
        }
    });
    let secured = sender.clone();
    server.on_authentication_complete(move |_, link, result| {
        let _ = secured.send(match result {
            Ok(()) => Event::Secured {
                conn: link.conn_handle(),
            },
            Err(error) => Event::PairingFailed(error),
        });
    });
    let disconnected = sender.clone();
    server.on_disconnect(move |_, reason| {
        let _ = disconnected.send(Event::Disconnected(reason));
    });
    server.on_unhandled_gap_event(move |event| {
        if u32::from(event.type_) != BLE_GAP_EVENT_NOTIFY_RX {
            return false;
        }
        // SAFETY: the type says which variant this is, and its buffer is live
        // until this returns.
        let (handle, value) = unsafe {
            let received = &event.__bindgen_anon_1.notify_rx;
            (received.attr_handle, bytes(received.om))
        };
        let _ = sender.send(Event::Notified { handle, value });
        true
    });

    let mut advertising = device.get_advertising().lock();
    // `esp32-nimble` has no field for the services we want from the phone.
    let mut data = field(FLAGS, &[LE_ONLY_DISCOVERABLE]);
    data.extend(field(SOLICIT_128, &ams::SERVICE.to_le_bytes()));
    advertising.set_raw_data(&data)?;
    advertising.set_raw_scan_response_data(&field(COMPLETE_NAME, NAME.as_bytes()))?;
    advertising.scan_response(true).start()?;
    log::info!("visible as \"{NAME}\"");
    Ok(events)
}

fn field(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut field = vec![data.len() as u8 + 1, kind];
    field.extend_from_slice(data);
    field
}

/// A paired iPhone whose music we follow.
pub struct Player {
    conn: u16,
    command: Characteristic,
    update: Characteristic,
    attribute: Characteristic,
    now: NowPlaying,
    /// What the current player accepts; almost nothing when none is open.
    supported: Vec<RemoteCommand>,
}

impl Player {
    /// Returns `None` while the iPhone does not offer AMS.
    pub fn follow(client: &Client, conn: u16) -> Result<Option<Self>, Error> {
        let Some(service) = client.service(conn, ams::SERVICE)? else {
            return Ok(None);
        };
        let all = client.characteristics(conn, service)?;
        let part = |uuid, name| find(&all, uuid).ok_or(Error::Missing(name));
        let player = Self {
            conn,
            command: part(ams::REMOTE_COMMAND, "playback commands")?,
            update: part(ams::ENTITY_UPDATE, "track updates")?,
            attribute: part(ams::ENTITY_ATTRIBUTE, "full track names")?,
            now: NowPlaying::default(),
            supported: Vec::new(),
        };
        // Before the writes, or the iPhone answers Invalid State.
        client.subscribe(conn, service, &all, player.update)?;
        client.subscribe(conn, service, &all, player.command)?;
        for wanted in NowPlaying::subscriptions() {
            client.write(conn, player.update.value, &wanted)?;
        }
        Ok(Some(player))
    }

    pub fn send(&self, client: &Client, command: RemoteCommand) -> Result<(), Error> {
        client.write(self.conn, self.command.value, &command.encode())
    }

    /// Whether an app is there to be controlled.
    pub fn open(&self) -> bool {
        self.supported.contains(&RemoteCommand::TogglePlayPause)
    }

    pub fn playing(&self) -> bool {
        self.now.playing()
    }

    /// Take in a notification. Returns what plays, if that changed.
    pub fn notified(
        &mut self,
        client: &Client,
        handle: u16,
        value: &[u8],
    ) -> Result<Option<&NowPlaying>, Error> {
        if handle == self.command.value {
            self.supported = supported_commands(value).collect();
            log::info!("the player takes {:?}", self.supported);
            if !self.open() {
                // The iPhone does not report a closed app as paused.
                self.now.playback = PlaybackInfo::default();
            }
            return Ok(None);
        }
        if handle != self.update.value {
            return Ok(None);
        }
        let mut update = match EntityUpdate::parse(value) {
            Ok(update) => update,
            Err(error) => {
                log::warn!("unreadable update: {error}");
                return Ok(None);
            }
        };
        let full;
        if update.truncated {
            let request = request_attribute(update.entity, update.attribute);
            client.write(self.conn, self.attribute.value, &request)?;
            let value = client.read(self.conn, self.attribute.value)?;
            full = String::from_utf8_lossy(&value).into_owned();
            update.value = &full;
        }
        Ok(self.now.apply(&update).then_some(&self.now))
    }
}
