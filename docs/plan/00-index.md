# Plan

Goal: show now-playing info on the CBR650R's TFT and drive playback from the
handlebar buttons, without the official app. Spotify is the first target, but
the bridge must not be built around it: later features (calls, notifications,
navigation, …) and other sources plug into the same pieces.

Three layers, kept separate:

1. **Bike link** — speaks the TFT's protocol (`docs/protocol.md`). Knows nothing
   about Spotify or any other source.
2. **Features** — music first; later calls, notifications, navigation. Each maps
   its data onto bike messages and button events back.
3. **Sources** — where a feature's data comes from. Spotify is the first music
   source; adding another must not touch layers 1 or 2.

Boundaries (interoperability work on our own bike, kept that way):

- No code, assets or keys from the official app enter the repo or get
  redistributed; the implementation is our own.
- Only the TFT's infotainment link. Nothing touching the ECU, ABS, immobiliser
  or anything else that changes how the bike runs.
- If released: our own name, no Honda branding, a "not affiliated with Honda"
  note.
- Screens stay glanceable while riding, like the stock ones.

Phases:

- 01 — Protocol research: done (`docs/protocol.md`)
- 02 — Capture real traffic: dropped; the field tests at the bike confirmed the
  protocol
- [03 — Protocol crate](03-protocol-crate.md): in progress
- [04 — Linux bike link](04-linux-bike-link.md): `scan` found the dash with
  `--all`; `info` only got as far as connecting (see the backlog)
- 05 — AMS desk test: done — iPhone gives an LE-only accessory now-playing and
  control while audio stays on the AirPods, and reconnects on its own
- [06 — ESP32 bridge box](06-esp32-box.md): in progress — the iPhone's music on
  the simulated dash and its buttons back; next is the bike
- [07 — iPhone app](07-iphone-app.md): in progress — Spotify on the dash works
  on the bike (now-playing, play/pause, next, volume, locked phone, reconnect
  after ignition); Apple Music and navigation after
- [08 — Simulator](08-simulator.md): in progress
