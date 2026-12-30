# 06 — ESP32 bridge box

Goal: a small board that stays on the bike and sits between the iPhone and the
dash, so the basics need no app, Spotify ID or Google key.

Board: Seeed XIAO ESP32-S3 (BLE only). The program is in `box/`, apart from the
workspace because it is built for another chip with Espressif's toolchain.

Paused (2026-12-30), before trying it on the bike: the point was to not need the
app, and without it the box gets only the text of each turn. The rider is happy
with the app. The backlog has what was considered ("The box without the app").

Steps:

1. Blink: done (2026-12-30), seen on the board.
2. iPhone to box: in progress. Pairing, now-playing, play/pause, next and
   reconnecting after a restart work with Spotify (2026-12-30). Open: starting a
   closed Spotify, see the backlog.
3. Notifications: in progress. A Messenger message and an incoming Messenger
   call arrive over ANCS with app, category, title and text (2026-12-30). With
   Live Activities off and the phone locked, Google Maps sends one for each
   turn, so navigation can work without a Google key; what it leaves out is in
   the backlog. Open: drawing the turns on the dash, and the first instruction.
4. Box to dash: in progress. With the simulator the box pairs, claims the
   buttons and draws a screen while the iPhone stays connected; a dash that was
   reset is paired again, and one holding another device's key is left alone
   (2026-12-30). It finds the bike by its name and pairs the Bluetooth way if
   asked to; that last part was tried with a simulator changed to demand it, and
   with one that had forgotten the pairing. Open: the bike itself.

At the bike: the dash holds one key, so the box needs a Bluetooth reset on the
dash first, and the app needs another reset to get the dash back. The box keeps
its log in flash; `box/read-log.py` prints it, with the box on USB.

Setup: `espup install --std --targets esp32s3`, `cargo install ldproxy`, and
`espflash`. Then `cargo run --release` in `box/` builds, flashes and follows the
log.
