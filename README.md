# RoadSnitch

An iPhone app that drives the Bluetooth TFT dash of a Honda CBR650R: now-playing
on the dash, playback from the handlebar buttons, and turn-by-turn screens.
Spotify is the first music source; the pieces are built so other sources and
features plug in.

| Music                                                                                              | Playlists                                                          | Navigation                                                                                            | Weather                                                      |
| -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| ![A song and its artist on the bike's dash, under the playlist's name](docs/images/dash-music.jpg) | ![Choosing a playlist on the dash](docs/images/dash-playlists.jpg) | ![Guidance on the dash: an arrow, the distance and the minutes left](docs/images/dash-navigation.jpg) | ![The weather now on the dash](docs/images/dash-weather.jpg) |

| The app's main page                                                                                                          | A route before starting                                                                                                           |
| ---------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| <img src="docs/images/app-map.jpg" width="280" alt="The app's map with search, home, work, favourites and the song playing"> | <img src="docs/images/app-route.jpg" width="280" alt="A route to Tokyo Tower drawn on the map, with its time and a Start button"> |

**This is a DIY project, not a finished product.** One rider built it for one
bike and shares it for others who like to tinker. You install it yourself, make
your own Spotify app and, for navigation, your own Google key, and refresh it
every week with a free Apple ID. It may not work on your bike or phone, a change
by Apple, Spotify or Google can break it, and there is no promise of support or
fixes. Use it at your own risk, and set things up while stopped, not while
riding.

**Not affiliated with, endorsed by or supported by Honda.** It talks only to the
dash's infotainment link, never to anything that changes how the bike runs, and
never writes the dash's firmware updater. The dash holds one pairing at a time,
so using RoadSnitch replaces the official app until you reset the pairing.

## Status

Music (Spotify), navigation and weather work on the author's bike: now-playing,
playlists and volume, turn-by-turn with routes started from the dash, with the
phone locked, and reconnecting after the ignition. See
[`docs/plan/00-index.md`](docs/plan/00-index.md) for the phases and
[`docs/backlog.md`](docs/backlog.md) for what is open.

Tested on one CBR650R with the Bluetooth TFT and one iPhone on iOS 27. Other
Hondas with the same kind of dash may work; nobody has tried.

## What it does not do

- **Calls and messages** do not show on the dash. No way was found that iOS
  allows an app.
- **Music other than Spotify** is not supported.
- **Android** is not supported; Honda's own app does more there.
- **Your saved places in Google Maps** cannot be read: Google offers no way to.
  The app keeps its own home, work and favourites.

## Maybe next: a little box on the bike

Some of that list is iOS saying no to apps, but not to Bluetooth accessories. So
the next experiment is a small ESP32 board that lives on the bike and sits
between the phone and the dash. If it works out, it could bring:

- message notifications and caller names on the dash
- now-playing from any music app, not only Spotify

The board is on order and nothing is built yet, so take this as an idea and not
a promise. The app will keep working without it.

## Privacy

RoadSnitch has no account and no tracking of its own, and sends nothing to its
author. It talks to:

- **Spotify**, for the music.
- **Google**, once you add a key: maps, place search and routes. When Google's
  place search is not to be had, Apple's is used.
- **Open-Meteo**, for the weather: your position, rounded to about a kilometre,
  or where the route goes.

Spotify's and Google's own libraries are part of the app; what they collect is
up to their privacy policies. Your Google key and Spotify login are kept in the
phone's Keychain. The app keeps a log for working out problems. It stays on the
phone unless you share it, and holds song titles but not the roads you ride.

## Setting it up

Music alone needs the first three steps. Navigation adds the fourth. Nothing
here has been walked through by anyone but the author, on one phone and one
bike, so expect to adjust.

You need: an iPhone on iOS 17 or later, a computer for the first install,
Spotify Premium, and the bike.

1. **Install the app.** It is not on the App Store, so it is sideloaded with
   [SideStore](https://sidestore.io), which signs it with your own Apple ID.
   Follow SideStore's instructions to install SideStore itself (that is the part
   that needs the computer), then add this source in SideStore and install
   RoadSnitch from it:
   `https://github.com/junjitree/roadsnitch/releases/latest/download/source.json`.
   With a free Apple ID the app must be refreshed in SideStore every 7 days.
   That is Apple's limit, not RoadSnitch's. Miss it and the app does not open
   until you refresh it, so check before a ride; your settings stay. The
   Shortcuts app can run SideStore's refresh on a schedule.
2. **Give it your own Spotify app.** Spotify only lets an app connect under the
   bundle ID its developer registered, and sideloading gives your copy a bundle
   ID of its own, so no build comes with a client ID: you make one. The app's
   Music page has these steps too, with buttons to copy what Spotify asks for.
   - Read your bundle ID on the About page of RoadSnitch's settings; it looks
     like `com.junjitree.roadsnitch.XXXXXXXXXX`.
   - In the
     [Spotify developer dashboard](https://developer.spotify.com/dashboard)
     create an app with the redirect URI `roadsnitch://spotify-callback`, the
     iOS SDK enabled, and that bundle ID.
   - Paste the new app's client ID into "Your Spotify app" on the Music page of
     RoadSnitch's settings, swipe RoadSnitch away and open it again, and tap
     "Connect Spotify". Tap it a second time if the settings ask, to allow
     playlists.
   - Delete Apple's Music app from the phone if you want the handlebar to start
     Spotify while it is closed: iOS otherwise hands the first press to Music.
3. **Pair the bike.** The dash keeps one pairing. On the dash, reset its
   Bluetooth pairing; while it shows that it is proceeding, tap "Scan for the
   dash" on the Bike page of RoadSnitch's settings and pick it (it appears as
   `HONDA BTU …`). To go back to the official app, reset the pairing on the dash
   again.
4. **For navigation, add your own Google key.** In Google Cloud make a project
   with billing switched on, enable "Navigation SDK", "Maps SDK for iOS" and
   "Places API (New)", and create an API key restricted to iOS apps with your
   bundle ID. Paste it into the Navigation page of RoadSnitch's settings; it is
   kept in the phone's Keychain and never leaves it except to Google. Each route
   asks Google for one destination, which is what Google bills; the settings
   have a daily limit on them. Read the next section first. Without a key the
   app is a music page.

## Weather

The dash's Weather page shows the weather now and over the next hours, where you
are or where the route goes. It needs no key, only your location, which iOS asks
about when the app is first opened. To get the weather the app sends that
position, rounded to about a kilometre, to Open-Meteo, whose free service is for
non-commercial use. [Weather data by Open-Meteo.com](https://open-meteo.com/),
under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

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
- `crates/roadsnitch-linux`: a Linux tool for the bike link, and a simulator of
  the dash for trying the app without the bike
  (`cargo run -p roadsnitch-linux -- simulator`, then "Simulator" on the
  Developer page of the app's settings).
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
