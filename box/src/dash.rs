//! The dash's side: finding it, pairing or proving we hold its key, and
//! keeping the music screen on it (`docs/protocol.md`).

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
    sys::esp_fill_random,
};
use esp32_nimble::{BLEAddress, BLEDevice, BLERemoteCharacteristic, BLEScan, utilities::BleUuid};
use roadsnitch_features::music::{self, Track};
use roadsnitch_proto::{
    assignment,
    gatt::{assignment as assign, data, security, vehicle},
    inbound::{self, Function},
    rand_core::{TryCryptoRng, TryRng},
    screen::{ScreenIds, capability},
    security::{KeyExchange, SessionKey, is_secured},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const SCAN_MS: i32 = 10_000;
/// Between attempts, so a dash that refuses us is not asked all the time.
const RETRY: Duration = Duration::from_secs(5);
/// How long the dash may take to answer a write with a notification.
const REPLY: Duration = Duration::from_secs(3);
/// How often to look whether the dash is still there.
const POLL: Duration = Duration::from_millis(500);
/// The iPhone sends title and artist one by one; draw once they stop coming.
const SETTLE: Duration = Duration::from_millis(150);
/// The pairing maths alone was measured to use about 12 KB.
const STACK: usize = 32 * 1024;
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
            if let Err(error) = block_on(dash.run()) {
                log::warn!("dash: {error}");
            }
            thread::sleep(RETRY);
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
        // Only the simulator advertises this service. The bike has to be
        // found by its name (`gatt::NAME_PREFIX`); left out for now, so that
        // a box on the desk does not take the bike from the app.
        let service = uuid(security::SERVICE);
        let Some(address) = BLEScan::new()
            .active_scan(true)
            .start(device, SCAN_MS, |found, data| {
                data.is_advertising_service(&service).then(|| found.addr())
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

        let mut client = device.new_client();
        client.connect(&address).await?;
        let mut link = Link::default();
        for service in client.get_services().await? {
            for found in service.get_characteristics().await? {
                if let BleUuid::Uuid128(uuid) = found.uuid() {
                    link.characteristics
                        .insert(u128::from_le_bytes(uuid), found.clone());
                }
            }
        }
        log::info!("dash connected");

        self.secure(&mut link, &address, saved, exchange).await?;
        let capability = match link.read(vehicle::DISPLAY_CAPABILITY).await {
            Ok(value) => value.first().copied().unwrap_or_default(),
            Err(error) => {
                log::warn!("dash: no display capability ({error}), assuming screens only");
                capability::SCREEN
            }
        };
        let results = link.subscribe(assign::CONTROL).await?;
        let buttons = link.subscribe(data::FUNCTION_SOURCE).await?;
        let receipts = link.subscribe(data::CONTROL_POINT).await?;

        let mut refused = 0;
        for write in assignment::setup_writes(true) {
            link.write(assign::CONTROL, &write).await?;
            match results.recv_timeout(REPLY) {
                Ok(raw) => refused += usize::from(!inbound::assignment_result(&raw)?.ok()),
                Err(_) => log::warn!("dash: no answer to an assignment"),
            }
        }
        link.write(assign::CONTROL, &assignment::END).await?;
        if refused > 0 {
            log::warn!("dash: {refused} assignments refused");
        }

        let mut ids = ScreenIds::new();
        self.take_tracks();
        for write in music::setup_writes(&mut ids, &self.track, capability, false) {
            link.send(&receipts, &write).await?;
        }
        log::info!("dash ready");

        while client.connected() {
            let mut redraw = self.take_tracks();
            match buttons.recv_timeout(POLL.min(SETTLE)) {
                Ok(raw) => match inbound::button(&raw) {
                    // Back on the app's screen: put it up again.
                    Ok(Function::ModeApp) => redraw = true,
                    Ok(Function::ModeDash) => {}
                    Ok(function) => {
                        log::info!("dash: {function:?} pressed");
                        self.presses.send(function)?;
                    }
                    Err(error) => log::warn!("dash: unreadable press: {error}"),
                },
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if redraw {
                let write = music::screen(&self.track).encode(ids.take());
                link.send(&receipts, &write).await?;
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

    /// Pair if the dash holds no key, else prove that we hold the same one.
    async fn secure(
        &self,
        link: &mut Link,
        address: &BLEAddress,
        saved: Option<SessionKey>,
        exchange: Option<KeyExchange>,
    ) -> Result<()> {
        let key = if is_secured(&link.read(security::STATUS).await?) {
            saved.ok_or("it holds another device's key: reset Bluetooth pairing on the dash")?
        } else {
            // A saved key and an empty slot: the dash was reset.
            let exchange = exchange.map_or_else(new_exchange, Ok)?;
            link.write(security::CONTROL_POINT, &exchange.request())
                .await?;
            let reply = link.read(security::DATA_SOURCE).await?;
            let key = exchange.session_key(&mut ChipRng, &reply)?;
            self.keys.save(address, &key)?;
            log::info!("dash paired");
            key
        };
        link.write(security::CONTROL_POINT, &key.validation_request())
            .await?;
        key.validation_result(&link.read(security::DATA_SOURCE).await?)?;
        log::info!("dash accepted our key");
        Ok(())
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

/// A connected dash's characteristics, by UUID.
#[derive(Default)]
struct Link {
    characteristics: HashMap<u128, BLERemoteCharacteristic>,
}

impl Link {
    fn characteristic(&mut self, uuid: u128) -> Result<&mut BLERemoteCharacteristic> {
        self.characteristics
            .get_mut(&uuid)
            .ok_or_else(|| format!("no characteristic {uuid:032x}").into())
    }

    async fn read(&mut self, uuid: u128) -> Result<Vec<u8>> {
        Ok(self.characteristic(uuid)?.read_value().await?)
    }

    /// Without response where the characteristic allows it: the dash refuses
    /// a write with response there.
    async fn write(&mut self, uuid: u128, value: &[u8]) -> Result<()> {
        let characteristic = self.characteristic(uuid)?;
        let response = !characteristic.can_write_no_response();
        characteristic.write_value(value, response).await?;
        Ok(())
    }

    async fn subscribe(&mut self, uuid: u128) -> Result<Receiver<Vec<u8>>> {
        let (sender, values) = mpsc::channel();
        self.characteristic(uuid)?
            .on_notify(move |value| {
                // Fails only once this connection is given up.
                let _ = sender.send(value.to_vec());
            })
            .subscribe_notify(true)
            .await?;
        Ok(values)
    }

    /// Send a screen command and wait for its receipt.
    async fn send(&mut self, receipts: &Receiver<Vec<u8>>, command: &[u8]) -> Result<()> {
        // Those that came too late for the command they belong to.
        while receipts.try_recv().is_ok() {}
        self.write(data::CONTROL_POINT, command).await?;
        match receipts.recv_timeout(REPLY) {
            Ok(raw) => log::info!("dash: {:?}", inbound::receipt(&raw)?),
            Err(_) => log::warn!("dash: no receipt for a screen"),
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
