# 03 — Protocol crate

Goal: a Rust crate, `roadsnitch-proto`, that encodes and decodes everything in
`docs/protocol.md`, with no Bluetooth and no OS dependency, so the same code
runs in the Linux prototype (phase 04) and later on an ESP32.

- `no_std` with `alloc`; no I/O, no async. Callers hand it bytes read from a
  characteristic and get bytes to write back.
- **Security:** the secure-exchange request (`02 ‖ modulus`), decoding the
  RSA-wrapped response into the AES-128 session key with its CRC check, the
  validation request, and the validation reply. CRC-16/ARC from a crate, not
  hand-rolled.
- **Assignments:** function assignment, HID volume assignment, colour
  registration, end marker; a 16-bit request-ID counter.
- **Screens:** live screen, menu screen, popup, empty popup, active indicators,
  request-app-mode; text truncation to the byte limits on code-point boundaries;
  a one-byte request-ID counter.
- **Inbound:** button notifications to a `Function` enum; receipts.
- Tests built from the byte layouts in `docs/protocol.md`, written by hand, plus
  the CRC-16/ARC check value from its catalogue entry.

Done when every message the phase 04 prototype needs is covered by tests and
`cargo clippy --all-targets -- -D warnings`, `cargo fmt --all` and `cargo test`
pass.
