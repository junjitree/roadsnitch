//! AssignmentService: claiming handlebar functions and registering colours.

use alloc::vec::Vec;

use crate::inbound::Function;
use crate::screen::Color;

pub(crate) const ASSIGN_FUNCTION: u8 = 0x01;
pub(crate) const REGISTER_COLOR: u8 = 0x02;

/// Event type: the TFT reports presses on FunctionNotificationSource.
const EVENT_NOTIFY: u8 = 0x02;
/// Event type: the TFT sends a HID usage to its central instead.
const EVENT_HID: u8 = 0x01;
const HID_PAGE_KEYBOARD: u8 = 0x07;

/// HID keyboard usage for volume up.
pub const HID_VOLUME_UP: u8 = 0x80;
/// HID keyboard usage for volume down.
pub const HID_VOLUME_DOWN: u8 = 0x81;

/// Written after the last assignment.
pub const END: [u8; 1] = [0x03];

/// Builds AssignmentControl writes, each with the next 16-bit request ID.
#[derive(Debug, Default)]
pub struct Assignments {
    last_id: u16,
}

impl Assignments {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pre-incremented, so the first ID sent is 1.
    fn next_id(&mut self) -> [u8; 2] {
        self.last_id = self.last_id.wrapping_add(1);
        self.last_id.to_le_bytes()
    }

    /// Ask for presses of `function` as notifications.
    pub fn notify(&mut self, function: Function) -> Vec<u8> {
        let [lo, hi] = self.next_id();
        alloc::vec![ASSIGN_FUNCTION, lo, hi, function as u8, EVENT_NOTIFY]
    }

    /// Ask for `function` to be sent as a HID keyboard usage.
    pub fn hid(&mut self, function: Function, usage: u8) -> Vec<u8> {
        let [lo, hi] = self.next_id();
        alloc::vec![
            ASSIGN_FUNCTION,
            lo,
            hi,
            function as u8,
            EVENT_HID,
            HID_PAGE_KEYBOARD,
            usage,
            0x00,
        ]
    }

    /// Define the RGB value the TFT draws for `color`.
    pub fn color(&mut self, color: Color, rgb: [u8; 3]) -> Vec<u8> {
        let [lo, hi] = self.next_id();
        alloc::vec![REGISTER_COLOR, lo, hi, color as u8, rgb[0], rgb[1], rgb[2]]
    }
}

/// The writes that claim the handlebar buttons, in order.
pub fn setup_writes(register_colors: bool) -> Vec<Vec<u8>> {
    use Function::*;
    let mut a = Assignments::new();
    let mut writes = alloc::vec![
        a.hid(VolumeUp, HID_VOLUME_UP),
        a.hid(VolumeDown, HID_VOLUME_DOWN),
    ];
    for f in [
        Previous, Next, Back, Select, VolumeMute, Menu, ModeApp, ModeDash,
    ] {
        writes.push(a.notify(f));
    }
    if register_colors {
        for (color, rgb) in PALETTE {
            writes.push(a.color(color, rgb));
        }
    }
    writes
}

/// RGB values registered for the colour IDs.
const PALETTE: [(Color, [u8; 3]); 17] = [
    (Color::Negative, [0xd6, 0x47, 0x47]),
    (Color::Positive, [0x38, 0xa8, 0x43]),
    (Color::GreenLight, [0x30, 0x9a, 0x87]),
    (Color::Green, [0x24, 0x73, 0x65]),
    (Color::GreenDark, [0x0b, 0x27, 0x22]),
    (Color::PurpleLight, [0x78, 0x46, 0xa3]),
    (Color::Purple, [0x57, 0x32, 0x7a]),
    (Color::PurpleDark, [0x27, 0x16, 0x37]),
    (Color::BlueLight, [0x45, 0x7a, 0xb1]),
    (Color::Blue, [0x34, 0x5c, 0x86]),
    (Color::BlueDark, [0x12, 0x1f, 0x2c]),
    (Color::OrangeLight, [0xd8, 0x84, 0x2b]),
    (Color::Orange, [0xaa, 0x69, 0x27]),
    (Color::OrangeDark, [0x4c, 0x28, 0x0a]),
    (Color::GreyLight, [0x71, 0x71, 0x71]),
    (Color::Grey, [0x4b, 0x4b, 0x4b]),
    (Color::GreyDark, [0x27, 0x27, 0x27]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_start_at_one_little_endian() {
        let mut a = Assignments::new();
        assert_eq!(a.notify(Function::Previous), [0x01, 0x01, 0x00, 0x01, 0x02]);
        assert_eq!(a.notify(Function::Next), [0x01, 0x02, 0x00, 0x02, 0x02]);
    }

    #[test]
    fn ids_wrap_through_high_byte() {
        let mut a = Assignments { last_id: 0x00ff };
        assert_eq!(&a.notify(Function::Menu)[1..3], &[0x00, 0x01]);
        let mut a = Assignments { last_id: 0xffff };
        assert_eq!(&a.notify(Function::Menu)[1..3], &[0x00, 0x00]);
    }

    #[test]
    fn hid_volume_layout() {
        let mut a = Assignments::new();
        assert_eq!(
            a.hid(Function::VolumeUp, HID_VOLUME_UP),
            [0x01, 0x01, 0x00, 0x05, 0x01, 0x07, 0x80, 0x00]
        );
    }

    #[test]
    fn color_layout() {
        let mut a = Assignments::new();
        assert_eq!(
            a.color(Color::Negative, [0xd6, 0x47, 0x47]),
            [0x02, 0x01, 0x00, 0x02, 0xd6, 0x47, 0x47]
        );
    }

    #[test]
    fn assignments_in_order() {
        let w = setup_writes(false);
        assert_eq!(w.len(), 10);
        assert_eq!(w[0], [0x01, 0x01, 0x00, 0x05, 0x01, 0x07, 0x80, 0x00]);
        assert_eq!(w[9], [0x01, 0x0a, 0x00, 0x0a, 0x02]);
        assert_eq!(setup_writes(true).len(), 27);
    }
}
