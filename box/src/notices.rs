//! The iPhone's notifications, over Apple Notification Center Service (ANCS).

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use roadsnitch_ancs::{Category, Change, Details, Event, Reader, gatt as ancs, request};

use crate::gatt::{Characteristic, Client, Error, find};

/// The most text to ask for, in bytes; the dash's longest text is shorter.
const MAX_TEXT: u16 = 200;
/// An answer that takes longer than this is not coming.
const ANSWER: Duration = Duration::from_secs(5);

struct Asked {
    category: Category,
    change: Change,
    until: Instant,
    reader: Reader,
}

/// A paired iPhone whose notifications we follow.
pub struct Notices {
    conn: u16,
    source: Characteristic,
    control: Characteristic,
    data: Characteristic,
    /// Notifications whose text to ask for; the iPhone answers one at a time.
    queue: VecDeque<Event>,
    asked: Option<Asked>,
}

pub struct Notice {
    pub category: Category,
    pub change: Change,
    pub details: Details,
}

impl Notices {
    /// Returns `None` while the iPhone does not offer ANCS.
    pub fn follow(client: &Client, conn: u16) -> Result<Option<Self>, Error> {
        let Some(service) = client.service(conn, ancs::SERVICE)? else {
            return Ok(None);
        };
        let all = client.characteristics(conn, service)?;
        let part = |uuid, name| find(&all, uuid).ok_or(Error::Missing(name));
        let notices = Self {
            conn,
            source: part(ancs::NOTIFICATION_SOURCE, "notifications")?,
            control: part(ancs::CONTROL_POINT, "questions about notifications")?,
            data: part(ancs::DATA_SOURCE, "notification text")?,
            queue: VecDeque::new(),
            asked: None,
        };
        // Events start with the last subscription, so be ready for text first.
        client.subscribe(conn, service, &all, notices.data)?;
        client.subscribe(conn, service, &all, notices.source)?;
        Ok(Some(notices))
    }

    /// Take in a value the iPhone sent. Returns a notification once its text
    /// is here.
    pub fn notified(&mut self, handle: u16, value: &[u8]) -> Option<Notice> {
        if handle == self.source.value {
            match Event::parse(value) {
                Ok(event) if event.pre_existing => {}
                Ok(event) if event.change == Change::Removed => {
                    log::info!("{:?} notification removed", event.category);
                    self.queue.retain(|queued| queued.uid != event.uid);
                }
                Ok(event) => self.queue.push_back(event),
                Err(error) => log::warn!("unreadable: {error}"),
            }
            return None;
        }
        if handle != self.data.value {
            return None;
        }
        let asked = self.asked.as_mut()?;
        let details = match asked.reader.push(value) {
            Ok(details) => details?,
            Err(error) => {
                log::warn!("unreadable text: {error}");
                self.asked = None;
                return None;
            }
        };
        let Asked {
            category, change, ..
        } = self.asked.take()?;
        Some(Notice {
            category,
            change,
            details,
        })
    }

    /// Ask for the next text, if none is on its way. Call often.
    pub fn ask(&mut self, client: &Client) {
        if let Some(asked) = &self.asked {
            if Instant::now() < asked.until {
                return;
            }
            log::warn!("no text came for a {:?} notification", asked.category);
            self.asked = None;
        }
        let Some(event) = self.queue.pop_front() else {
            return;
        };
        match client.write(self.conn, self.control.value, &request(event.uid, MAX_TEXT)) {
            Ok(()) => {
                self.asked = Some(Asked {
                    category: event.category,
                    change: event.change,
                    until: Instant::now() + ANSWER,
                    reader: Reader::default(),
                });
            }
            Err(error) => log::warn!("{:?} notification: {error}", event.category),
        }
    }
}
