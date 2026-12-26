# 07 — iPhone app

Decided: the bridge is an iPhone app talking to the TFT directly, like the
official app. The ESP32 box is deferred (see the backlog); it may come later as
an add-on.

Order: Spotify on the dash first, then Apple Music, then navigation.

Limits of this route, accepted: an iOS app cannot see other apps' now-playing or
notifications, so only players with their own SDK work (Spotify, Apple Music via
MusicKit / `MPMusicPlayerController`); no notifications or caller names.

## Music

- Spotify through Spotify's iOS SDK (App Remote): now-playing for the dash,
  play/pause, next and previous track from handlebar presses (the music page's
  mapping). Needs a Spotify developer app (client ID, redirect URI).
- Known risk: Spotify's SDK README asks apps to disconnect App Remote when they
  go to the background, and says music must be playing when connecting or iOS
  suspends Spotify. So a handlebar press after Spotify has been idle, or while
  our app is backgrounded, may do nothing until the phone is taken out. Untested
  whether a backgrounded app (kept awake by the dash link) can hold the
  connection anyway; that is the key test once the dash link is in the app. The
  official app likely has the same weakness.
- Built: `SpotifyController` (now-playing, previous / play-pause / next).
  Authorizes through `SPTSessionManager` (PKCE, no server) and keeps the session
  with its refresh token in the Keychain, so a background relaunch by the dash
  can renew access and reconnect without the phone in hand. A press while
  disconnected reconnects first, then runs (only the latest such press, and none
  if Spotify gives no answer). On the phone 2026-12-19: authorizing,
  now-playing, the app's playback buttons, and reconnecting after a force-quit
  of roadsnitch without authorizing again (the Keychain session, renewed in the
  background) all work. Limit, seen in the live log: App Remote connects only to
  a Spotify session that our app opened through Connect Spotify; once Spotify is
  swiped away or ended by iOS, every connect fails at once until Connect Spotify
  is tapped again. Answered by a Web API fallback (`SpotifyWebAPI`, needs
  Premium and a network): when App Remote is not connected, presses go through
  Spotify's servers and now-playing is polled. Verified 2026-12-19 with Spotify
  reopened by hand: play/pause worked, about 0.25 s from press to sent. Polling
  only runs while iOS lets the app run, so with the phone locked a track change
  Spotify makes on its own reaches the dash at the next press or wake, not at
  once (unverified at the bike). Pausing: iOS suspends a paused Spotify in the
  background within seconds (the Web API listed no devices about 7 s after a
  pause; with App Remote connected, Spotify cut the link about 30 s after a
  pause, app on screen). Neither App Remote nor the Web API can wake it.

  Order of routes for a press (`SpotifyController.perform`): App Remote if
  connected; iOS (`viaSystem`, local) if iOS reports no network, or if Spotify
  was seen with a player within `runningWindow`; else the Web API. Through iOS
  the press reaches Spotify about 10 ms after it is made (log 2026-12-19, every
  press), against about 125 ms to send over the Web API plus Spotify's relay to
  the phone; it also resumes after a pause without the Web API's "not running"
  and the switch to Spotify it caused. Now-playing is read back from the Web API
  1 and 3 s after (`runningReadDelays`). While a press starts a Spotify that was
  not running, the dash's music page says "Starting Spotify..." and play/pause,
  track and playlist presses are ignored without the click (volume still works),
  until another app's audio plays or `startingWindow` passes. If Spotify does
  not show up, the dash says "Open Spotify on phone" and presses from the
  background only check for it until it is listed again. Two routes start a
  Spotify that is not running, for a press that the Web API finds so
  (`SpotifyController.webCommand`):
  - App on screen (`openAndPlay`): the Connect handoff, Spotify app only
    (`.clientOnly`), which opens Spotify and returns to the app, plus a Web API
    play on the phone once Spotify's servers list it. Verified 2026-12-19 with
    Spotify closed by hand and after a 32 s pause: listed after about 1 s,
    playing about 2 s after the press, back in the app; the Web API play is what
    started the music, the handoff reported nothing back. Spotify flashes its
    handoff screen (an X) on the way.
  - In the background, as dash presses arrive (`viaSystem`): the command goes
    through iOS's private MediaRemote framework, as the lock screen's buttons do
    (`MediaRemote`). A toggle launches a closed Spotify, and another, sent while
    no other app's audio plays (`heardStarting`), makes it play: verified on
    2026-12-20 from a locked phone with the Apple Music app deleted. With that
    app installed iOS gives it the toggle instead, and iOS does not say which
    app it would choose (`MRMediaRemoteGetNowPlayingApplicationDisplayID`
    answered "none" right after Spotify paused). A single play started nothing.
    With no network (a request to Spotify's servers that fails), play/pause is
    also iOS's toggle, since Spotify may be playing; a press waiting on a token
    renewal that gets no answer, or older than `staleAfter` when its request
    fails, is dropped; unverified on the phone.

  Tried and dropped: resuming on the phone by device ID alone (only helps in the
  seconds before suspension); App Remote's `authorizeAndPlayURI` (plays, but its
  login step ends in Spotify's web login page in the browser); opening Spotify
  by its `spotify:` link (works, but leaves the rider in Spotify). Private API:
  fine sideloaded, never on the App Store. Setup:
  1. Spotify developer dashboard: create an app with redirect URI
     `roadsnitch://spotify-callback`, iOS SDK enabled, and the bundle ID the app
     shows on screen: iloader appends the free account's team ID, giving
     `com.junjitree.roadsnitch.<TEAMID>` for the user's Apple ID.
  2. Paste that app's client ID (not a secret) into the Music page of
     RoadSnitch's settings and open the app again. No build carries one.

- Our own app stays reachable while locked: Core Bluetooth's `bluetooth-central`
  background mode wakes it on dash notifications, and state restoration
  relaunches it after iOS ends it (not after the rider swipes it away).
- Playlists (built, 2026-12-20, not yet run): Music on the main menu opens a
  list (`Page::Playlists`, `Pages::playlists_screen`), one entry per screen:
  "Now playing" first, then each of the rider's Spotify playlists. Up and down
  move, right picks the entry and goes to the music page (a playlist starts
  playing, "Now playing" changes nothing), left returns to the main menu. Menu
  on the music page goes up one level, to the list. Picking the playlist already
  playing carries on where it is (`SpotifyController.play` compares the player's
  context URI). The app reads the playlists from the Web API
  (`SpotifyWebAPI.playlists`, the playlist-read scopes, so one more tap on
  Connect Spotify), keeps them in UserDefaults for a dash that wakes the app
  locked, and plays one by its context URI (`SpotifyController.playPlaylist`),
  starting a closed Spotify first the way a play press does. All playlists are
  listed (the rider's call), after Liked Songs, which the app adds as the
  collection context of the rider's account (`SpotifyWebAPI.likedSongs`).
- Apple Music afterwards, through Apple's own framework.

## Dash link

Works on the bike (field test, 2026-12-19; `DashLink.swift`, Rust via
`crates/roadsnitch-ios`): pick the dash, pair during the dash's "PROCEEDING"
window after a pairing reset, claim the buttons, put up the music screen and
redraw it on Spotify changes. Verified with the phone locked: play/pause, next,
volume (up/down, through `SystemVolume`), and reconnecting by itself after an
ignition cycle, about 4 s from connect to the screen. The saved key survived
reinstalling the app. Titles in Japanese render. The rider switches the dash to
the app's screen with a long press; with the engine off the dash's own battery
warning covers it first. Presses as the music page in `docs/protocol.md`: Back =
previous track, Select = next, Previous/Next (up/down) = volume, long press down
= play/pause. The session key is kept in the Keychain, readable after first
unlock. Every GATT exchange goes to an on-screen log, shareable from the phone.

Still open from the bike:

- Whether iOS bonded at the link layer; the app does not log it.
- Whether the dash's title keeps up when a track changes on its own with the
  phone locked (see the auto-handoff entry in the backlog).

## Live log

The app also streams its log lines over Tailscale (`LogUplink.swift`) to the
address typed under "Live log" on the Developer page of its settings; empty, as
it comes, is off. What the dash's screens say, road names included, is only
logged while it is on. The receiver, `tools/log-sink.py`, runs on a machine on
the tailnet, for example as a systemd user service that starts on boot. Lines
sent while the receiver is down are lost; the on-screen log keeps them.

The field may list several addresses, comma-separated, tried in order with a
short connect timeout, e.g. `100.64.0.1:8766,192.168.1.10:8766`: the receiver's
Tailscale address, then its home-network one. The second is for home, when
SideStore's WireGuard tunnel is on: iOS runs one VPN at a time, so Tailscale is
off then, and the lines cross the home network unencrypted. Give the receiver
the same addresses.

## Navigation

Turn-by-turn from Google's Navigation SDK for iOS. The Google Maps app itself
shares guidance only with CarPlay/Android Auto, and CarPlay needs Apple-licensed
hardware.

### What it does

As close to the Google Maps app as an app of our own can get:

- **Pick a destination:**
  - search with recent places, through Google's Places API (New) on the rider's
    key, counted against a daily limit, with MapKit's search as the fallback
    when Google refuses or the limit is reached;
  - favourites kept in RoadSnitch (home, work, starred places);
  - a place or directions link shared from the Google Maps app (share sheet),
    which also covers Google's saved places, since no API reads them.
- **Preview** the route: time, distance, alternatives, then Start.
- **Navigate** with the Navigation SDK: Google's routing, traffic and rerouting;
  voice prompts; guidance with the phone locked. Read the turn-by-turn data feed
  (`GMSNavigatorListener` `didChangeNavInfo`, `GMSNavigationNavInfo` /
  `GMSNavigationStepInfo`: maneuver, distances, road name, lanes, roundabout
  exit, ETA).
- **Map each step onto dash screens**: pick the TFT's built-in arrow / lane
  icon, text within its 30-byte limit, nav colours (green).
- **Get it to the dash** over the same link as music, switching the dash to
  navigation when a route starts.

### Google key and cost

Decided 2026-12-20:

- **Each user brings their own API key**, pasted once into the app's settings
  and kept in the Keychain. No key is built into the app: the IPA is a public
  release, and a key inside it can be read out in a minute and used with any
  bundle ID claimed, so nothing would limit what it ran up.
- The key needs a Google Cloud project with billing, the "Navigation SDK", "Maps
  SDK for iOS" and "Places API (New)" APIs, and should be restricted to those
  and to the app's bundle ID.
- Pricing, from Google's pricing page (2026-12-20): Navigation Request is billed
  per destination set, 1,000 a month free, then $25 per 1,000; starting guidance
  and reroutes are not billed. Maps SDK map loads are free without a map ID.
- The Navigation SDK's quotas cannot be lowered ("Adjustable: No" in the
  console), so there is no hard cap on Google's side. The app counts
  destinations and refuses past a daily limit the user sets, which guards
  against our own bugs; a budget alert only emails.

### Google's terms

Checked 2026-12-20; the rider's own call, decided the same day: keep Google.

- The Google Maps Platform Terms, section 3.2.3(f) "No Use in Embedded Vehicle
  Systems", forbid using the Core Services "in connection with any Customer
  Application or device embedded in a vehicle". The Navigation SDK for iOS is on
  the Core Services list, and its section of the Service Specific Terms (13) has
  no vehicle exception. Sending guidance to the bike's dash breaks that clause.
- It is a contract between each key's owner and Google, not law. The exposure is
  that key or Cloud account being suspended. The README says so, so anyone
  adding their own key knows what they agree to.
- What the terms do allow and require, followed here: guidance without a Google
  map (13.1); no non-Google map beside it (13.2); caching only latitude and
  longitude (13.3); Google attribution where its content is shown. Not followed
  in full, see the backlog: the guidance now shows on Google's map in the app,
  the names of places routed to or saved are kept, and the app's log holds each
  screen sent to the dash, road names and time left included.
- Fallbacks if the key is cut off, both read only in part: Apple MapKit
  directions (the Apple Maps clauses of the developer agreement not read in
  full) with our own guidance; Ferrostar (BSD) with a self-hosted Valhalla on
  OpenStreetMap data. Mapbox needs a paid licence for any vehicle use.

### Built so far

The dash side (`roadsnitch_features::navigation`, `places`, `pages`): the
guidance screen, its "End?" confirmation, the places a route can be started to
while none runs, and notices about a route being found; `docs/protocol.md` has
the screens. The app's "Play a demo route" button plays a made-up route through
it.

The Google source (`GoogleNavigation`, `PlaceSearch`, `NavigationScreen`): the
key field, place search, recents, favourites and Home and Work, a route preview
on Google's map, guidance feeding `DashLink.showRoute`, a route started from the
dash, a motorcycle-routes toggle and the daily limit. Run on the phone and
against the fake dash; what the bike has and has not shown is in the backlog.
Not built: a place shared from Google Maps.

## Before starting

- Bike link code, decided: `roadsnitch-proto` stays the one implementation and
  is linked into the app as a Rust static library (`crates/roadsnitch-ios`,
  device only), behind a small hand-written C interface (no UniFFI). Swift does
  the UI, Core Bluetooth and Spotify. `roadsnitch-proto` already builds for
  `aarch64-apple-ios` from Linux; linking into an app is unverified.
- CI builds: the repo is private, so GitHub's macOS runner minutes are limited
  on a free plan; check the current allowance.
- Build and install without paying Apple, in use: build on GitHub's macOS
  runners (no Mac needed); a run on main publishes a release and a SideStore
  source (`tools/altstore-source.py`, version `0.1.<run number>`). SideStore,
  installed once over USB with iloader on a free Apple ID, installs and
  refreshes over WireGuard (see the backlog), weekly before the 7-day signature
  runs out. Source URL:
  `https://github.com/junjitree/roadsnitch/releases/latest/download/source.json`.
  Fallback: a paid developer account (99 USD/year), with this iPhone registered
  on it (signature valid a year).
- Check what a shared Google Maps directions link contains (stops expected;
  dragged route shape probably not).
- Not verified: whether Google Maps' lock-screen Live Activity reaches
  accessories via ANCS. If it did, it would be a no-app fallback; testable from
  the T14 like the AMS desk test.
