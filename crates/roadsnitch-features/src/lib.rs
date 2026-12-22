//! What the bridge shows and does on the TFT, built on `roadsnitch-proto`
//! and independent of where the data comes from (Spotify, Apple Music, …).

#![no_std]

extern crate alloc;

pub mod music;
pub mod navigation;
pub mod pages;
pub mod places;
pub mod weather;
