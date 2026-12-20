# RoadSnitch

An iPhone app that drives the Bluetooth TFT dash of a Honda CBR650R: now-playing
on the dash, playback from the handlebar buttons, and turn-by-turn screens.
Spotify is the first music source; the pieces are built so other sources and
features plug in.

**Not affiliated with, endorsed by or supported by Honda.** It talks only to the
dash's infotainment link, never to anything that changes how the bike runs, and
never writes the dash's firmware updater. The dash holds one pairing at a time,
so using RoadSnitch replaces the official app until you reset the pairing.

## Status

Music (Spotify) works on the bike: now-playing, play/pause, next track, volume,
with the phone locked, and reconnecting after the ignition. Navigation screens,
the main menu and playlists are built and not yet tried on the bike. See
[`docs/plan/00-index.md`](docs/plan/00-index.md) for the phases and
[`docs/backlog.md`](docs/backlog.md) for what is open.

## Navigation and Google's terms

Navigation uses Google's Navigation SDK with an API key each rider adds
themselves; none is built in. Google's Maps Platform Terms, section 3.2.3(f),
forbid using its services with a device embedded in a vehicle, and sending
guidance to the dash does exactly that. Adding your key means accepting that
risk to your own Google Cloud account.

## Layout

- `crates/roadsnitch-proto`: the dash protocol, encoding only
  ([`docs/protocol.md`](docs/protocol.md)).
- `crates/roadsnitch-features`: music, navigation and the menu as dash screens
  and button meanings.
- `crates/roadsnitch-ios`: the C interface the iPhone app calls.
- `crates/roadsnitch-linux`: a Linux tool for the bike link, and a fake dash for
  testing the app without the bike.
- `ios/`: the iPhone app (SwiftUI); built by GitHub Actions, no Mac needed.

## Building

Rust: `cargo test` at the root. The iPhone app: run the "iOS app" workflow; it
produces an unsigned `.ipa` to sideload. Builds from `main` are released with a
SideStore/AltStore source at
`https://github.com/junjitree/roadsnitch/releases/latest/download/source.json`.
Notes on installing are in
[`docs/plan/07-iphone-app.md`](docs/plan/07-iphone-app.md).

## License

MIT; see [`LICENSE`](LICENSE).
