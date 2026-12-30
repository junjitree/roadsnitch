//! Reading and writing the services of a phone that connected to us.
//!
//! `esp32-nimble` offers this only for connections the board opened itself, so
//! this calls NimBLE directly. NimBLE answers on its own task; the callbacks
//! here copy each answer into a channel and the caller waits on it.

use std::{
    cell::Cell,
    ffi::c_void,
    fmt,
    sync::{
        OnceLock,
        mpsc::{self, Receiver, Sender},
    },
    time::Duration,
};

use esp_idf_svc::sys::{
    BLE_GATT_DSC_CLT_CFG_UUID16, BLE_HS_EDONE, BLE_UUID_TYPE_16, BLE_UUID_TYPE_128, ble_gatt_attr,
    ble_gatt_chr, ble_gatt_dsc, ble_gatt_error, ble_gatt_svc, ble_gattc_disc_all_chrs,
    ble_gattc_disc_all_dscs, ble_gattc_disc_svc_by_uuid, ble_gattc_read_long, ble_gattc_write_flat,
    ble_hs_mbuf_to_flat, ble_uuid_any_t, ble_uuid_t, ble_uuid128_t, os_mbuf,
};

/// Longer than NimBLE's own limit on a request, so it normally answers first.
const REPLY_TIMEOUT: Duration = Duration::from_secs(35);
/// The longest value an attribute may have (Bluetooth Core, Vol 3 Part F).
const MAX_VALUE: u16 = 512;
/// What a 16-bit UUID is short for (Bluetooth Core, Vol 3 Part B).
const BASE_UUID: u128 = 0x00000000_0000_1000_8000_00805f9b34fb;
const NOTIFY: [u8; 2] = [1, 0];

#[derive(Debug)]
pub enum Error {
    /// NimBLE's or the phone's status code.
    Status(i32),
    Timeout,
    Missing(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status(code) => write!(f, "status {code:#x}"),
            Self::Timeout => f.write_str("no answer"),
            Self::Missing(what) => write!(f, "the phone does not offer {what}"),
        }
    }
}

enum Reply {
    Service(Service),
    Characteristic(Characteristic),
    Descriptor { handle: u16, uuid: u128 },
    Value(Vec<u8>),
    Done(Result<(), Error>),
}

/// A reply and the request it belongs to, so that one arriving after its
/// request was given up on is not taken for an answer to the next.
type Tagged = (usize, Reply);

static REPLIES: OnceLock<Sender<Tagged>> = OnceLock::new();

#[derive(Clone, Copy)]
pub struct Service {
    start: u16,
    end: u16,
}

#[derive(Clone, Copy)]
pub struct Characteristic {
    definition: u16,
    pub value: u16,
    uuid: u128,
}

/// The one user of NimBLE's client side; requests go out one at a time.
pub struct Client {
    replies: Receiver<Tagged>,
    request: Cell<usize>,
}

impl Client {
    /// Returns `None` if there is one already.
    pub fn take() -> Option<Self> {
        let (sender, replies) = mpsc::channel();
        REPLIES.set(sender).ok()?;
        Some(Self {
            replies,
            request: Cell::new(0),
        })
    }

    pub fn service(&self, conn: u16, uuid: u128) -> Result<Option<Service>, Error> {
        let uuid = ble_uuid128_t {
            u: ble_uuid_t {
                type_: BLE_UUID_TYPE_128 as _,
            },
            value: uuid.to_le_bytes(),
        };
        let mut found = None;
        self.run(
            // SAFETY: NimBLE copies the UUID before it returns.
            |tag| unsafe { ble_gattc_disc_svc_by_uuid(conn, &uuid.u, Some(on_service), tag) },
            |reply| {
                if let Reply::Service(service) = reply {
                    found = Some(service);
                }
            },
        )?;
        Ok(found)
    }

    pub fn characteristics(
        &self,
        conn: u16,
        service: Service,
    ) -> Result<Vec<Characteristic>, Error> {
        let mut found = Vec::new();
        self.run(
            // SAFETY: takes only plain values and a callback that lives forever.
            |tag| unsafe {
                ble_gattc_disc_all_chrs(
                    conn,
                    service.start,
                    service.end,
                    Some(on_characteristic),
                    tag,
                )
            },
            |reply| {
                if let Reply::Characteristic(characteristic) = reply {
                    found.push(characteristic);
                }
            },
        )?;
        Ok(found)
    }

    /// Ask the phone to notify us of changes to `characteristic`.
    pub fn subscribe(
        &self,
        conn: u16,
        service: Service,
        all: &[Characteristic],
        characteristic: Characteristic,
    ) -> Result<(), Error> {
        // Its descriptors run up to the next characteristic.
        let end = all
            .iter()
            .map(|other| other.definition)
            .filter(|definition| *definition > characteristic.value)
            .min()
            .map_or(service.end, |next| next - 1);
        let mut switch = None;
        self.run(
            // SAFETY: takes only plain values and a callback that lives forever.
            |tag| unsafe {
                ble_gattc_disc_all_dscs(conn, characteristic.value, end, Some(on_descriptor), tag)
            },
            |reply| {
                if let Reply::Descriptor { handle, uuid } = reply
                    && uuid == short(BLE_GATT_DSC_CLT_CFG_UUID16 as u16)
                {
                    switch = Some(handle);
                }
            },
        )?;
        self.write(
            conn,
            switch.ok_or(Error::Missing("notifications"))?,
            &NOTIFY,
        )
    }

    pub fn write(&self, conn: u16, handle: u16, data: &[u8]) -> Result<(), Error> {
        let len = data.len().try_into().map_err(|_| Error::Status(-1))?;
        self.run(
            // SAFETY: the pointer and length are of one slice, and NimBLE
            // copies it before it returns.
            |tag| unsafe {
                ble_gattc_write_flat(conn, handle, data.as_ptr().cast(), len, Some(on_write), tag)
            },
            |_| (),
        )
    }

    pub fn read(&self, conn: u16, handle: u16) -> Result<Vec<u8>, Error> {
        let mut value = Vec::new();
        self.run(
            // SAFETY: takes only plain values and a callback that lives forever.
            |tag| unsafe { ble_gattc_read_long(conn, handle, 0, Some(on_read), tag) },
            |reply| {
                if let Reply::Value(part) = reply {
                    value.extend(part);
                }
            },
        )?;
        Ok(value)
    }

    /// Start a request and hand its replies to `each` until it is over.
    fn run(
        &self,
        start: impl FnOnce(*mut c_void) -> i32,
        mut each: impl FnMut(Reply),
    ) -> Result<(), Error> {
        let request = self.request.get().wrapping_add(1);
        self.request.set(request);
        // A number, never followed as a pointer.
        match start(request as *mut c_void) {
            0 => {}
            code => return Err(Error::Status(code)),
        }
        loop {
            match self.replies.recv_timeout(REPLY_TIMEOUT) {
                Ok((tag, _)) if tag != request => {}
                Ok((_, Reply::Done(result))) => return result,
                Ok((_, reply)) => each(reply),
                Err(_) => return Err(Error::Timeout),
            }
        }
    }
}

pub fn find(all: &[Characteristic], uuid: u128) -> Option<Characteristic> {
    all.iter().copied().find(|found| found.uuid == uuid)
}

/// Copy a value out of NimBLE's buffer.
///
/// # Safety
///
/// `buffer` must be null or a live NimBLE packet.
pub unsafe fn bytes(buffer: *const os_mbuf) -> Vec<u8> {
    if buffer.is_null() {
        return Vec::new();
    }
    let mut value = vec![0; usize::from(MAX_VALUE)];
    let mut len = 0;
    // SAFETY: the caller vouches for `buffer`; `value` has room for MAX_VALUE.
    unsafe { ble_hs_mbuf_to_flat(buffer, value.as_mut_ptr().cast(), MAX_VALUE, &mut len) };
    value.truncate(len.into());
    value
}

const fn short(uuid: u16) -> u128 {
    BASE_UUID | (uuid as u128) << 96
}

/// `None` for the 32-bit kind, which nothing here looks for.
fn uuid(any: &ble_uuid_any_t) -> Option<u128> {
    // SAFETY: every variant starts with the type, which says which one it is.
    unsafe {
        match u32::from(any.u.type_) {
            BLE_UUID_TYPE_16 => Some(short(any.u16_.value)),
            BLE_UUID_TYPE_128 => Some(u128::from_le_bytes(any.u128_.value)),
            _ => None,
        }
    }
}

fn reply(tag: *mut c_void, reply: Reply) {
    if let Some(replies) = REPLIES.get() {
        // Fails only once the client is gone, with nobody left to tell.
        let _ = replies.send((tag as usize, reply));
    }
}

/// The request's end, if this callback marks it: anything but success is.
///
/// # Safety
///
/// `error` must be the pointer NimBLE gave the callback.
unsafe fn over(error: *const ble_gatt_error) -> Option<Reply> {
    // SAFETY: NimBLE always passes a valid error, also for success.
    match i32::from(unsafe { (*error).status }) {
        0 => None,
        code if code == BLE_HS_EDONE as i32 => Some(Reply::Done(Ok(()))),
        code => Some(Reply::Done(Err(Error::Status(code)))),
    }
}

extern "C" fn on_service(
    _conn: u16,
    error: *const ble_gatt_error,
    service: *const ble_gatt_svc,
    tag: *mut c_void,
) -> i32 {
    // SAFETY: NimBLE's own pointers; the service is only absent at the end.
    let (over, service) = unsafe { (over(error), service.as_ref()) };
    if let Some(done) = over {
        reply(tag, done);
    } else if let Some(service) = service {
        reply(
            tag,
            Reply::Service(Service {
                start: service.start_handle,
                end: service.end_handle,
            }),
        );
    }
    0
}

extern "C" fn on_characteristic(
    _conn: u16,
    error: *const ble_gatt_error,
    characteristic: *const ble_gatt_chr,
    tag: *mut c_void,
) -> i32 {
    // SAFETY: as in `on_service`.
    let (over, characteristic) = unsafe { (over(error), characteristic.as_ref()) };
    if let Some(done) = over {
        reply(tag, done);
    } else if let Some(characteristic) = characteristic
        && let Some(uuid) = uuid(&characteristic.uuid)
    {
        reply(
            tag,
            Reply::Characteristic(Characteristic {
                definition: characteristic.def_handle,
                value: characteristic.val_handle,
                uuid,
            }),
        );
    }
    0
}

extern "C" fn on_descriptor(
    _conn: u16,
    error: *const ble_gatt_error,
    _characteristic: u16,
    descriptor: *const ble_gatt_dsc,
    tag: *mut c_void,
) -> i32 {
    // SAFETY: as in `on_service`.
    let (over, descriptor) = unsafe { (over(error), descriptor.as_ref()) };
    if let Some(done) = over {
        reply(tag, done);
    } else if let Some(descriptor) = descriptor
        && let Some(uuid) = uuid(&descriptor.uuid)
    {
        reply(
            tag,
            Reply::Descriptor {
                handle: descriptor.handle,
                uuid,
            },
        );
    }
    0
}

extern "C" fn on_write(
    _conn: u16,
    error: *const ble_gatt_error,
    _value: *mut ble_gatt_attr,
    tag: *mut c_void,
) -> i32 {
    // SAFETY: as in `on_service`. A write is answered once, success included.
    reply(tag, unsafe { over(error) }.unwrap_or(Reply::Done(Ok(()))));
    0
}

extern "C" fn on_read(
    _conn: u16,
    error: *const ble_gatt_error,
    value: *mut ble_gatt_attr,
    tag: *mut c_void,
) -> i32 {
    // SAFETY: as in `on_service`; the buffer is live until this returns.
    unsafe {
        if let Some(done) = over(error) {
            reply(tag, done);
        } else if let Some(value) = value.as_ref() {
            reply(tag, Reply::Value(bytes(value.om)));
        }
    }
    0
}
