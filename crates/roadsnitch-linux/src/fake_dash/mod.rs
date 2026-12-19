//! `fake-dash`: stand in for the TFT on the desk (docs/plan/08-fake-dash.md).
//! Serves the dash's GATT services the way the bike showed them, advertises
//! the security service, and puts a page in the browser that draws what the
//! app sends and turns clicks and keys into handlebar presses.

pub mod state;
pub mod view;
pub mod web;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, MutexGuard};

use bluer::Uuid;
use bluer::adv::{Advertisement, Type};
use bluer::gatt::local::{
    Application, Characteristic, CharacteristicNotifier, CharacteristicNotify,
    CharacteristicNotifyMethod, CharacteristicRead, CharacteristicWrite, CharacteristicWriteMethod,
    CharacteristicWriteRequest, ReqError, Service,
};
use futures::FutureExt;
use futures::future::BoxFuture;
use roadsnitch_proto::dash;
use roadsnitch_proto::gatt::{assignment, data, security, vehicle};
use roadsnitch_proto::screen::capability;
use roadsnitch_proto::security::SessionKey;
use tokio::sync::{Mutex, mpsc};

use self::state::Dash;
use self::web::Event;
use crate::{Result, keystore, pairing};

/// What the app sees in a scan. Not the bike's name: the app finds a dash
/// by the advertised security service, and the scan list shows this
/// computer's name anyway once connected.
const LOCAL_NAME: &str = "fake dash";

/// The bike reported every capability (field test, 2026-12-19).
const DISPLAY_CAPABILITY: u8 = capability::INDICATOR | capability::POPUP | capability::SCREEN;

pub const DEFAULT_LISTEN: &str = "127.0.0.1:8770";

/// A notification session the phone opened, if it is still open.
type Notifier = Mutex<Option<CharacteristicNotifier>>;

/// The state the GATT callbacks and the page share.
pub struct Shared {
    dash: std::sync::Mutex<Dash>,
    assignments: Notifier,
    receipts: Notifier,
    functions: Notifier,
    /// The phone is subscribed to presses: as near to "connected" as the
    /// GATT server can tell.
    connected: AtomicBool,
}

impl Shared {
    pub fn new(key: Option<SessionKey>) -> Self {
        Self {
            dash: std::sync::Mutex::new(Dash::new(key)),
            assignments: Mutex::new(None),
            receipts: Mutex::new(None),
            functions: Mutex::new(None),
            connected: AtomicBool::new(false),
        }
    }

    /// A panic while holding the lock leaves the state usable: every change
    /// to it is a whole assignment.
    fn dash(&self) -> MutexGuard<'_, Dash> {
        self.dash.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn json(&self) -> String {
        view::json(&self.dash(), self.connected.load(Ordering::Relaxed))
    }

    async fn notify(&self, notifier: &Notifier, what: &str, value: Vec<u8>) {
        let mut slot = notifier.lock().await;
        let sent = match slot.as_mut() {
            Some(n) => n.notify(value).await.map_err(|e| e.to_string()),
            None => Err("the phone is not subscribed".into()),
        };
        if let Err(e) = sent {
            self.dash().note(format!("{what} not sent: {e}"));
        }
    }
}

fn uuid(u: u128) -> Uuid {
    Uuid::from_u128(u)
}

/// A read answered by `f` from the shared state.
fn read(
    shared: &Arc<Shared>,
    f: impl Fn(&mut Dash, usize) -> Option<Vec<u8>> + Send + Sync + 'static,
) -> CharacteristicRead {
    let shared = shared.clone();
    CharacteristicRead {
        read: true,
        fun: Box::new(move |req| {
            let value = f(&mut shared.dash(), usize::from(req.offset));
            async move { value.ok_or(ReqError::InvalidOffset) }.boxed()
        }),
        ..Default::default()
    }
}

type WriteFun = Arc<dyn Fn(Arc<Shared>, Vec<u8>) -> BoxFuture<'static, ()> + Send + Sync>;

/// A write handled by `f`. Writes arrive whole: everything the app sends
/// fits one packet at the MTU the bike accepts, so a write at an offset
/// (a long write) is refused rather than half-handled.
fn write(shared: &Arc<Shared>, without_response: bool, f: WriteFun) -> CharacteristicWrite {
    let shared = shared.clone();
    CharacteristicWrite {
        write: !without_response,
        write_without_response: without_response,
        method: CharacteristicWriteMethod::Fun(Box::new(
            move |value, req: CharacteristicWriteRequest| {
                if req.offset != 0 {
                    shared
                        .dash()
                        .note(format!("refusing a write at offset {}", req.offset));
                    return async { Err(ReqError::InvalidOffset) }.boxed();
                }
                let fut = f(shared.clone(), value);
                async move {
                    fut.await;
                    Ok(())
                }
                .boxed()
            },
        )),
        ..Default::default()
    }
}

/// Keep the phone's notification session for `pick`'s notifier.
fn notify(
    shared: &Arc<Shared>,
    pick: fn(&Shared) -> &Notifier,
    presses: bool,
) -> CharacteristicNotify {
    let shared = shared.clone();
    CharacteristicNotify {
        notify: true,
        method: CharacteristicNotifyMethod::Fun(Box::new(move |notifier| {
            let shared = shared.clone();
            async move {
                let stopped = notifier.stopped();
                *pick(&shared).lock().await = Some(notifier);
                if presses {
                    shared.connected.store(true, Ordering::Relaxed);
                    shared.dash().note("phone subscribed to presses");
                    tokio::spawn(async move {
                        stopped.await;
                        shared.connected.store(false, Ordering::Relaxed);
                        shared
                            .dash()
                            .note("phone unsubscribed from presses (gone?)");
                    });
                }
            }
            .boxed()
        })),
        ..Default::default()
    }
}

fn characteristic(u: u128) -> Characteristic {
    Characteristic {
        uuid: uuid(u),
        ..Default::default()
    }
}

fn application(shared: &Arc<Shared>, key_path: PathBuf) -> Application {
    let security_write: WriteFun = Arc::new(move |shared, value| {
        let key_path = key_path.clone();
        async move {
            let issued = shared.dash().security_write(&value);
            if let Some(key) = issued {
                let saved = keystore::save_to(&key_path, &key);
                if let Err(e) = saved {
                    shared.dash().note(format!("saving the key failed: {e}"));
                }
            }
        }
        .boxed()
    });
    let assignment_write: WriteFun = Arc::new(|shared, value| {
        async move {
            let (result, mode) = shared.dash().assignment_write(&value);
            if let Some(result) = result {
                shared
                    .notify(&shared.assignments, "assignment result", result)
                    .await;
            }
            if let Some(f) = mode {
                shared
                    .notify(&shared.functions, "mode", dash::function(f).to_vec())
                    .await;
            }
        }
        .boxed()
    });
    let screen_write: WriteFun = Arc::new(|shared, value| {
        async move {
            let receipt = shared.dash().screen_write(&value);
            if let Some(r) = receipt {
                shared.notify(&shared.receipts, "receipt", r.to_vec()).await;
            }
        }
        .boxed()
    });

    Application {
        services: vec![
            Service {
                uuid: uuid(security::SERVICE),
                primary: true,
                characteristics: vec![
                    Characteristic {
                        write: Some(write(shared, false, security_write)),
                        ..characteristic(security::CONTROL_POINT)
                    },
                    Characteristic {
                        read: Some(read(shared, |d, offset| d.data_source(offset))),
                        ..characteristic(security::DATA_SOURCE)
                    },
                    Characteristic {
                        read: Some(read(shared, |d, _| Some(d.security_status()))),
                        ..characteristic(security::STATUS)
                    },
                ],
                ..Default::default()
            },
            Service {
                uuid: uuid(assignment::SERVICE),
                primary: true,
                characteristics: vec![Characteristic {
                    // The bike refuses a write request here (ATT 0x03).
                    write: Some(write(shared, true, assignment_write)),
                    notify: Some(notify(shared, |s| &s.assignments, false)),
                    ..characteristic(assignment::CONTROL)
                }],
                ..Default::default()
            },
            Service {
                uuid: uuid(vehicle::SERVICE),
                primary: true,
                characteristics: vec![Characteristic {
                    read: Some(read(shared, |d, _| {
                        d.note("← display capability");
                        Some(vec![DISPLAY_CAPABILITY])
                    })),
                    ..characteristic(vehicle::DISPLAY_CAPABILITY)
                }],
                ..Default::default()
            },
            Service {
                uuid: uuid(data::SERVICE),
                primary: true,
                characteristics: vec![
                    Characteristic {
                        write: Some(write(shared, false, screen_write)),
                        notify: Some(notify(shared, |s| &s.receipts, false)),
                        ..characteristic(data::CONTROL_POINT)
                    },
                    Characteristic {
                        notify: Some(notify(shared, |s| &s.functions, true)),
                        ..characteristic(data::FUNCTION_SOURCE)
                    },
                ],
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

async fn handle(shared: &Shared, key_path: &PathBuf, event: Event) {
    match event {
        Event::Press(button) => {
            let f = shared.dash().press(button);
            if let Some(f) = f {
                shared
                    .notify(&shared.functions, "press", dash::function(f).to_vec())
                    .await;
            }
        }
        Event::Reset => {
            shared.dash().reset();
            match std::fs::remove_file(key_path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => shared
                    .dash()
                    .note(format!("removing {} failed: {e}", key_path.display())),
            }
        }
    }
}

pub async fn run(listen: SocketAddr) -> Result<()> {
    let session = bluer::Session::new().await?;
    let adapter = session.default_adapter().await?;
    adapter.set_powered(true).await?;
    // BlueZ itself reads the phone's services on connect; iOS answers that
    // with a pairing request, and without an agent BlueZ refuses it and
    // drops the link a few seconds later, before the app gets anywhere.
    let was_pairable = adapter.is_pairable().await?;
    adapter.set_pairable(true).await?;
    let _agent = session.register_agent(pairing::agent()).await?;

    let key_path = keystore::fake_dash_path()?;
    let key = keystore::load_from(&key_path)?;
    let shared = Arc::new(Shared::new(key));
    {
        let mut dash = shared.dash();
        let line = match dash.paired() {
            true => format!("holding a key from {}", key_path.display()),
            false => "key slot empty: the app will pair".into(),
        };
        dash.note(line);
    }

    let _app = adapter
        .serve_gatt_application(application(&shared, key_path.clone()))
        .await?;
    let _adv = adapter
        .advertise(Advertisement {
            advertisement_type: Type::Peripheral,
            service_uuids: [uuid(security::SERVICE)].into(),
            local_name: Some(LOCAL_NAME.into()),
            discoverable: Some(true),
            ..Default::default()
        })
        .await?;
    println!(
        "advertising on {} ({}); in the app choose this computer, listed as a dash",
        adapter.name(),
        adapter.address().await?
    );

    let (tx, mut rx) = mpsc::unbounded_channel();
    tokio::spawn(web::serve(listen, shared.clone(), tx));
    loop {
        tokio::select! {
            event = rx.recv() => match event {
                Some(e) => handle(&shared, &key_path, e).await,
                None => break,
            },
            _ = tokio::signal::ctrl_c() => break,
        }
    }
    // Leave the adapter as open as we found it.
    if !was_pairable {
        adapter.set_pairable(false).await?;
    }
    Ok(())
}
