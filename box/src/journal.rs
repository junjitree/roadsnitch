//! Keeps the box's log in its flash, so what happened on the bike can be read
//! later at the desk (`read-log.py`). Goes round: the newest lines replace the
//! oldest.

use std::{
    error::Error,
    sync::{
        Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

use esp_idf_svc::{
    log::{EspIdfLogFilter, EspLogger},
    partition::EspPartition,
    sys::{EspError, esp_reset_reason},
    systime::EspSystemTime,
};
use log::{Log, Metadata, Record};

const PARTITION: &str = "log";
/// What erased flash reads as. Never part of UTF-8 text.
const BLANK: u8 = 0xff;
/// Only our own lines: the libraries' would push them out.
const OURS: &str = "roadsnitch";

static LOGGER: Logger = Logger {
    usb: EspLogger::new(EspIdfLogFilter::new()),
    flash: Mutex::new(None),
};

struct Logger {
    usb: EspLogger,
    flash: Mutex<Option<Sender<String>>>,
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.usb.enabled(metadata)
    }

    fn log(&self, record: &Record) {
        self.usb.log(record);
        if !record.target().starts_with(OURS) {
            return;
        }
        let line = format!(
            "{:>9} {} {}\n",
            EspSystemTime.now().as_millis(),
            record.level().as_str().get(..1).unwrap_or_default(),
            record.args()
        );
        // A log that cannot be kept is no reason to stop the box.
        if let Ok(flash) = self.flash.lock()
            && let Some(flash) = &*flash
        {
            let _ = flash.send(line);
        }
    }

    fn flush(&self) {}
}

/// Log to USB and to the flash from now on. Call once.
pub fn start() -> Result<(), Box<dyn Error>> {
    log::set_logger(&LOGGER)?;
    log::set_max_level(log::LevelFilter::Info);
    match Ring::open() {
        Ok(ring) => {
            let (lines, to_write) = mpsc::channel();
            thread::Builder::new()
                .stack_size(4096)
                .spawn(move || keep(ring, &to_write))?;
            *LOGGER.flash.lock().map_err(|_| "log lock")? = Some(lines);
        }
        Err(error) => log::warn!("this log is not kept: {error}"),
    }
    // SAFETY: only reads why the chip started.
    let reason = unsafe { esp_reset_reason() };
    log::info!("=== started, reset reason {reason}");
    Ok(())
}

fn keep(mut ring: Ring, lines: &Receiver<String>) {
    for line in lines {
        if let Err(error) = ring.append(line.as_bytes()) {
            // Over USB only: this thread is what writes the log.
            eprintln!("keeping the log failed: {error}");
            return;
        }
    }
}

/// Text written round and round a partition. The sector after the one being
/// written is always blank, which is how the end is found again.
struct Ring {
    flash: EspPartition,
    sector: usize,
    size: usize,
    at: usize,
}

impl Ring {
    fn open() -> Result<Self, Box<dyn Error>> {
        // SAFETY: the only place that opens this partition, and it is called
        // once: a second `start` fails before it gets here.
        let flash = unsafe { EspPartition::new(PARTITION) }?.ok_or("no log partition")?;
        let mut ring = Self {
            sector: flash.erase_size(),
            size: flash.size(),
            at: 0,
            flash,
        };
        ring.at = ring.end()?;
        Ok(ring)
    }

    /// Where the text ends: in the only used sector followed by a blank one.
    fn end(&mut self) -> Result<usize, EspError> {
        let mut used = Vec::new();
        for start in (0..self.size).step_by(self.sector) {
            let mut first = [BLANK];
            self.flash.read(start, &mut first)?;
            used.push(first != [BLANK]);
        }
        let Some(last) = (0..used.len()).find(|&i| used[i] && !used[(i + 1) % used.len()]) else {
            // Nothing written yet, or not by us.
            self.flash.erase(0, self.size)?;
            return Ok(0);
        };
        let mut text = vec![BLANK; self.sector];
        self.flash.read(last * self.sector, &mut text)?;
        let len = text
            .iter()
            .rposition(|byte| *byte != BLANK)
            .map_or(0, |i| i + 1);
        Ok((last * self.sector + len) % self.size)
    }

    fn append(&mut self, mut text: &[u8]) -> Result<(), EspError> {
        while !text.is_empty() {
            let used = self.at % self.sector;
            if used == 0 {
                self.flash
                    .erase((self.at + self.sector) % self.size, self.sector)?;
            }
            let (now, later) = text.split_at(text.len().min(self.sector - used));
            self.flash.write(self.at, now)?;
            self.at = (self.at + now.len()) % self.size;
            text = later;
        }
        Ok(())
    }
}
