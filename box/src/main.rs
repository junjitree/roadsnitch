//! RoadSnitch box: for now it only blinks, to prove the toolchain and board.

use std::{thread, time::Duration};

use esp_idf_svc::{
    hal::{gpio::PinDriver, peripherals::Peripherals},
    log::EspLogger,
    sys::{EspError, link_patches},
};

const BLINK: Duration = Duration::from_millis(500);

fn main() -> Result<(), EspError> {
    link_patches();
    EspLogger::initialize_default();

    // The XIAO's own light is on GPIO21 and lit when the pin is low.
    let mut light = PinDriver::output(Peripherals::take()?.pins.gpio21)?;
    log::info!("RoadSnitch box is awake");
    loop {
        light.set_low()?;
        log::info!("light on");
        thread::sleep(BLINK);
        light.set_high()?;
        log::info!("light off");
        thread::sleep(BLINK);
    }
}
