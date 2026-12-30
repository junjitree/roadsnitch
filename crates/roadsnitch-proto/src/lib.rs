//! Encoding and decoding for the Honda TFT's BLE link, as documented in
//! `docs/protocol.md`. No I/O: callers pass in bytes read from a
//! characteristic and get back bytes to write.

#![no_std]

extern crate alloc;

pub mod assignment;
pub mod dash;
pub mod gatt;
pub mod inbound;
pub mod screen;
pub mod security;
pub mod session;

/// The random number traits [`security::KeyExchange`] takes.
pub use rsa::rand_core;

mod checksum;

/// Errors from decoding what the TFT sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The TFT answered with a single status byte instead of a payload.
    Rejected(u8),
    /// A payload did not have the length its message type requires.
    Length { expected: usize, actual: usize },
    /// The session key's CRC did not match.
    Checksum,
    /// RSA or AES decryption failed.
    Decrypt,
    /// Validation reply carried a status other than success.
    Status(u8),
    /// A byte did not name any known value of its field.
    Unknown { field: &'static str, value: u8 },
    /// Text was not UTF-8.
    Text,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Rejected(b) => write!(f, "TFT rejected the request with status {b:#04x}"),
            Error::Length { expected, actual } => {
                write!(f, "expected {expected} bytes, got {actual}")
            }
            Error::Checksum => f.write_str("session key CRC mismatch"),
            Error::Decrypt => f.write_str("decryption failed"),
            Error::Status(b) => write!(f, "TFT returned status {b:#04x}"),
            Error::Unknown { field, value } => write!(f, "unknown {field} {value:#04x}"),
            Error::Text => f.write_str("text is not UTF-8"),
        }
    }
}

impl core::error::Error for Error {}
