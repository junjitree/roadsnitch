# 04 — Linux bike link

Goal: prove the bike link end to end from the T14 laptop (Linux, BlueZ) at the
bike, before any ESP32 exists.

A CLI, `roadsnitch-linux`, on `bluer` (BlueZ's official Rust bindings):

- `scan`: find the dash and print its advertised services.
- `info`: read the Vehicle Information characteristics (series code, display
  capability, switch type) without pairing.
- `pair`: run the secure exchange and validation, and save the session key per
  dash MAC address (requires "Reset Bluetooth pairing" on the dash first).
- `show`: reconnect with the saved key, register buttons, send a test live
  screen in the music layout, then print button presses until Ctrl-C; each press
  redraws the screen with the button's name.
- `frames`: print every byte `show` would send, with no Bluetooth.

Built and checked on a desktop without the bike: tests, the `frames` dry run,
and a BLE `scan` through BlueZ. Not yet run against the dash.

On the T14:

```sh
git pull
cargo run -p roadsnitch-linux -- scan            # find the dash's address
cargo run -p roadsnitch-linux -- info <MAC>      # safe: reads only
# dash: General → "Reset Bluetooth pairing" (the official app must re-pair after)
cargo run -p roadsnitch-linux -- pair <MAC>
cargo run -p roadsnitch-linux -- show <MAC> --title "…" --artist "…"
```

Capture each session alongside: `sudo btmon -w captures/<name>.btsnoop`.

Run `btmon` alongside each run to keep an HCI capture in `captures/`.

Answers along the way: whether the dash wants OS-level bonding, whether it asks
the rider to confirm a new device, and whether the saved key survives a power
cycle.
