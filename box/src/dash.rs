//! The dash's side: finding it, running the shared conversation with it
//! (`roadsnitch_proto::session`), and keeping the music screen on it.

use std::{
    collections::HashMap,
    convert::Infallible,
    error::Error,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

use esp_idf_svc::{
    hal::{cpu::Core, task::block_on, task::thread::ThreadSpawnConfiguration},
    nvs::{EspDefaultNvs, EspDefaultNvsPartition},
    sys::{
        BLE_ATT_ERR_INSUFFICIENT_AUTHEN, BLE_ATT_ERR_INSUFFICIENT_ENC, BLE_HS_ERR_ATT_BASE,
        esp_fill_random,
    },
};
use esp32_nimble::{
    BLEAddress, BLEClient, BLEDevice, BLEError, BLERemoteCharacteristic, BLEScan,
    utilities::BleUuid,
};
use roadsnitch_features::music::{self, Track};
use roadsnitch_proto::{
    gatt::{NAME_PREFIX, data, security},
    inbound::{self, Function},
    rand_core::{TryCryptoRng, TryRng},
    screen::ScreenIds,
    security::{KeyExchange, SessionKey},
    session::{self, Answer, Ready, Session, Step},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const SCAN_MS: i32 = 10_000;
/// Between attempts to find or reach a dash.
const RETRY: Duration = Duration::from_secs(5);
/// Between attempts at a dash that turned us down, which may hold another
/// device's key: each attempt takes its one connection from that device.
const REFUSED_RETRY: Duration = Duration::from_secs(30);
/// How long the dash may take to answer a write with a notification.
const REPLY: Duration = Duration::from_secs(3);
/// How long to wait for a press before looking for a new track.
const POLL: Duration = Duration::from_millis(100);
/// The iPhone sends title and artist one by one; draw once they stop coming.
const SETTLE: Duration = Duration::from_millis(150);
/// The pairing maths alone was measured to use about 12 KB.
const STACK: usize = 32 * 1024;
/// How long a connection may take to close.
const HANG_UP: Duration = Duration::from_secs(3);
const NVS_NAMESPACE: &str = "dash-keys";

/// Run the dash link on a thread of its own: draws the tracks it is sent and
/// reports the buttons pressed.
pub fn start(tracks: Receiver<Track>, presses: Sender<Function>) -> Result<()> {
    let keys = Keys(EspDefaultNvs::new(
        EspDefaultNvsPartition::take()?,
        NVS_NAMESPACE,
        true,
    )?);
    let usual = ThreadSpawnConfiguration::get().unwrap_or_default();
    ThreadSpawnConfiguration {
        name: Some(c"dash"),
        stack_size: STACK,
        // The pairing maths fills a core for seconds; Bluetooth and the
        // iPhone's side are on the other one.
        pin_to_core: Some(Core::Core1),
        ..Default::default()
    }
    .set()?;
    let thread = thread::Builder::new().stack_size(STACK).spawn(move || {
        let mut dash = Dash {
            keys,
            tracks,
            presses,
            track: nothing(),
        };
        loop {
            let mut wait = RETRY;
            if let Err(error) = block_on(dash.run()) {
                log::warn!("dash: {error}");
                if error.is::<session::Error>() {
                    wait = REFUSED_RETRY;
                }
            }
            thread::sleep(wait);
        }
    });
    usual.set()?;
    thread?;
    Ok(())
}

/// What to show while the iPhone plays nothing or is not there.
pub fn nothing() -> Track {
    Track {
        app: "RoadSnitch".into(),
        title: "Nothing playing".into(),
        artist: String::new(),
        playing: false,
    }
}

struct Dash {
    keys: Keys,
    tracks: Receiver<Track>,
    presses: Sender<Function>,
    track: Track,
}

impl Dash {
    /// Find a dash and serve it until it is gone.
    async fn run(&mut self) -> Result<()> {
        let device = BLEDevice::take();
        // The bike goes by its name; only the simulator advertises the service.
        let service = uuid(security::SERVICE);
        let Some(address) = BLEScan::new()
            .active_scan(true)
            .start(device, SCAN_MS, |found, data| {
                let named = data
                    .name()
                    .is_some_and(|name| name.starts_with(NAME_PREFIX.as_bytes()));
                (named || data.is_advertising_service(&service)).then(|| found.addr())
            })
            .await?
        else {
            return Ok(());
        };
        log::info!("dash found: {address}");
        let saved = self.keys.load(&address)?;
        // Before connecting: this takes seconds and the dash may not wait.
        let exchange = match saved {
            Some(_) => None,
            None => Some(new_exchange()?),
        };

        let mut link = Link::new(device.new_client());
        let result = async {
            link.connect(&address).await?;
            log::info!("dash connected");
            let ready = self.converse(&mut link, &address, saved, exchange).await?;
            self.serve(&mut link, ready).await
        }
        .await;
        // Dropping the client would leave the connection open, and the dash
        // busy with it.
        link.hang_up();
        result
    }

    /// Run the shared conversation until the dash is ready for screens.
    async fn converse(
        &self,
        link: &mut Link,
        address: &BLEAddress,
        saved: Option<SessionKey>,
        exchange: Option<KeyExchange>,
    ) -> Result<Ready> {
        let (mut session, mut step) = Session::new(saved, exchange, true);
        loop {
            let value;
            let answer = match step {
                Step::Read(uuid) => match link.read(uuid).await {
                    Ok(read) => {
                        value = read;
                        Answer::Value(&value)
                    }
                    Err(error) if link.client.connected() => {
                        log::warn!("dash: reading {uuid:032x}: {error}");
                        Answer::Failed
                    }
                    Err(error) => return Err(error),
                },
                Step::Write(uuid, write) => {
                    link.write(uuid, &write).await?;
                    Answer::Done
                }
                Step::Subscribe(uuid) => {
                    link.subscribe(uuid).await?;
                    Answer::Done
                }
                Step::Ask(uuid, write) => match link.ask(uuid, &write).await? {
                    Some(reply) => {
                        value = reply;
                        Answer::Value(&value)
                    }
                    None => Answer::Failed,
                },
                Step::MakeKeys => Answer::Keys(new_exchange()?),
                Step::Save(key) => {
                    self.keys.save(address, &key)?;
                    log::info!("dash gave us a key");
                    Answer::Done
                }
                Step::Secured => {
                    log::info!("dash accepted our key");
                    Answer::Done
                }
                Step::Ready(ready) => {
                    log::info!("dash is set up: {ready:?}");
                    return Ok(ready);
                }
            };
            step = session.answer(&mut ChipRng, answer)?;
        }
    }

    /// Draw the music and pass on presses until the dash is gone.
    async fn serve(&mut self, link: &mut Link, ready: Ready) -> Result<()> {
        let mut ids = ScreenIds::new();
        self.take_tracks();
        for write in music::setup_writes(&mut ids, &self.track, ready.capability, false) {
            link.send(&write).await?;
        }
        log::info!("dash ready");
        while link.client.connected() {
            let mut redraw = self.take_tracks();
            if let Some(raw) = link.next(data::FUNCTION_SOURCE, POLL)? {
                match inbound::button(&raw) {
                    // Back on the app's screen: put it up again.
                    Ok(Function::ModeApp) => {
                        log::info!("dash shows our screen");
                        redraw = true;
                    }
                    Ok(Function::ModeDash) => log::info!("dash shows its own screen"),
                    Ok(function) => {
                        log::info!("dash: {function:?} pressed");
                        self.presses.send(function)?;
                    }
                    Err(error) => log::warn!("dash: unreadable press: {error}"),
                }
            }
            if redraw {
                let write = music::screen(&self.track).encode(ids.take());
                link.send(&write).await?;
            }
        }
        log::info!("dash gone");
        Ok(())
    }

    /// Take in the newest track. Returns whether it differs from the one
    /// shown.
    fn take_tracks(&mut self) -> bool {
        let before = self.track.clone();
        let mut wait = Duration::ZERO;
        while let Ok(track) = self.tracks.recv_timeout(wait) {
            self.track = track;
            wait = SETTLE;
        }
        self.track != before
    }
}

fn new_exchange() -> Result<KeyExchange> {
    log::info!("making a key pair for the dash");
    let started = Instant::now();
    let exchange = KeyExchange::new(&mut ChipRng)?;
    log::info!("key pair made in {} ms", started.elapsed().as_millis());
    Ok(exchange)
}

fn uuid(uuid: u128) -> BleUuid {
    BleUuid::from_uuid128(uuid.to_le_bytes())
}

/// A dash, its characteristics by UUID, and what it notifies.
struct Link {
    client: BLEClient,
    characteristics: HashMap<u128, BLERemoteCharacteristic>,
    notifications: HashMap<u128, Receiver<Vec<u8>>>,
}

impl Link {
    fn new(client: BLEClient) -> Self {
        Self {
            client,
            characteristics: HashMap::new(),
            notifications: HashMap::new(),
        }
    }

    async fn connect(&mut self, address: &BLEAddress) -> Result<()> {
        self.client.connect(address).await?;
        for service in self.client.get_services().await? {
            for found in service.get_characteristics().await? {
                if let BleUuid::Uuid128(uuid) = found.uuid() {
                    self.characteristics
                        .insert(u128::from_le_bytes(uuid), found.clone());
                }
            }
        }
        Ok(())
    }

    fn hang_up(&mut self) {
        if let Err(error) = self.client.disconnect() {
            log::warn!("dash: hanging up: {error}");
        }
        let started = Instant::now();
        while self.client.connected() && started.elapsed() < HANG_UP {
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn characteristic(&mut self, uuid: u128) -> Result<&mut BLERemoteCharacteristic> {
        self.characteristics
            .get_mut(&uuid)
            .ok_or_else(|| format!("no characteristic {uuid:032x}").into())
    }

    /// Pair the Bluetooth way if that is what `result` failed for. Returns
    /// whether to try again.
    async fn bond_if_asked<T>(
        &mut self,
        result: &std::result::Result<T, BLEError>,
    ) -> Result<bool> {
        const WANTS_BOND: [u32; 2] = [
            BLE_HS_ERR_ATT_BASE + BLE_ATT_ERR_INSUFFICIENT_AUTHEN,
            BLE_HS_ERR_ATT_BASE + BLE_ATT_ERR_INSUFFICIENT_ENC,
        ];
        if !matches!(result, Err(error) if WANTS_BOND.contains(&error.code())) {
            return Ok(false);
        }
        log::info!("dash wants a Bluetooth pairing first");
        self.client.secure_connection().await?;
        Ok(true)
    }

    async fn read(&mut self, uuid: u128) -> Result<Vec<u8>> {
        let mut result = self.characteristic(uuid)?.read_value().await;
        if self.bond_if_asked(&result).await? {
            result = self.characteristic(uuid)?.read_value().await;
        }
        Ok(result?)
    }

    /// Without response where the characteristic allows it: the dash refuses
    /// a write with response there.
    async fn write(&mut self, uuid: u128, value: &[u8]) -> Result<()> {
        let characteristic = self.characteristic(uuid)?;
        let response = !characteristic.can_write_no_response();
        let mut result = characteristic.write_value(value, response).await;
        if self.bond_if_asked(&result).await? {
            result = self
                .characteristic(uuid)?
                .write_value(value, response)
                .await;
        }
        Ok(result?)
    }

    async fn subscribe(&mut self, uuid: u128) -> Result<()> {
        let (sender, values) = mpsc::channel();
        self.characteristic(uuid)?
            .on_notify(move |value| {
                // Fails only once this connection is given up.
                let _ = sender.send(value.to_vec());
            })
            .subscribe_notify(true)
            .await?;
        self.notifications.insert(uuid, values);
        Ok(())
    }

    /// The next notification, if one comes in time.
    fn next(&self, uuid: u128, wait: Duration) -> Result<Option<Vec<u8>>> {
        let values = self.notifications.get(&uuid).ok_or("not subscribed")?;
        match values.recv_timeout(wait) {
            Ok(value) => Ok(Some(value)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err("notifications ended".into()),
        }
    }

    /// Write, and wait for the notification that answers it.
    async fn ask(&mut self, uuid: u128, value: &[u8]) -> Result<Option<Vec<u8>>> {
        // Those that came too late for the write they belong to.
        while self.next(uuid, Duration::ZERO)?.is_some() {}
        self.write(uuid, value).await?;
        self.next(uuid, REPLY)
    }

    /// Send a screen command and wait for its receipt.
    async fn send(&mut self, command: &[u8]) -> Result<()> {
        match self.ask(data::CONTROL_POINT, command).await? {
            Some(raw) => log::info!("dash: {:?}", inbound::receipt(&raw)?),
            None => log::warn!("dash: no receipt for a screen"),
        }
        Ok(())
    }
}

/// The session key of each dash, in the chip's flash.
struct Keys(EspDefaultNvs);

impl Keys {
    fn name(address: &BLEAddress) -> String {
        address
            .as_be_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn load(&self, address: &BLEAddress) -> Result<Option<SessionKey>> {
        let mut key = SessionKey(Default::default());
        let len = key.0.len();
        let found = self.0.get_blob(&Self::name(address), &mut key.0)?;
        let whole = found.is_some_and(|found| found.len() == len);
        Ok(whole.then_some(key))
    }

    fn save(&self, address: &BLEAddress, key: &SessionKey) -> Result<()> {
        Ok(self.0.set_blob(&Self::name(address), &key.0)?)
    }
}

/// The chip's random number generator. It is truly random only while the
/// radio is on, which it is whenever this link runs.
struct ChipRng;

impl TryRng for ChipRng {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> std::result::Result<u32, Infallible> {
        let mut bytes = [0; 4];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u32::from_ne_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> std::result::Result<u64, Infallible> {
        let mut bytes = [0; 8];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u64::from_ne_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, out: &mut [u8]) -> std::result::Result<(), Infallible> {
        // SAFETY: the pointer and length are of one slice.
        unsafe { esp_fill_random(out.as_mut_ptr().cast(), out.len()) };
        Ok(())
    }
}

impl TryCryptoRng for ChipRng {}
