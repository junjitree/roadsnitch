# 06 — ESP32 bridge box

Goal: a small board that stays on the bike and sits between the iPhone and the
dash, so the basics need no app, Spotify ID or Google key.

Board: Seeed XIAO ESP32-S3 (BLE only). The program is in `box/`, apart from the
workspace because it is built for another chip with Espressif's toolchain.

Steps:

1. Blink: done (2026-12-30), seen on the board.
2. iPhone to box: in progress. Pairing, now-playing, play/pause, next and
   reconnecting after a restart work with Spotify (2026-12-30). Open: starting a
   closed Spotify, see the backlog.
3. Notifications: in progress. A Messenger message and an incoming Messenger
   call arrive over ANCS with app, category, title and text (2026-12-30). Google
   Maps guiding a route showed a live card that did not arrive; with Live
   Activities off, neither the lock screen nor the box got anything at a
   standstill. Open: whether it sends notifications at real turns, which decides
   whether navigation can work without a Google key.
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
