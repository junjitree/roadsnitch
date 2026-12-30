# Backlog

- **Review loop over the C interface (`roadsnitch-ios`, 2026-12-23): open after
  both rounds; the second still found real problems, so this is INCOMPLETE, not
  converged.** Every function agrees between Rust, the header and the Swift
  calls, and no allocation is leaked or freed twice (by reading). Open:
  - _A popup is taken as shown once it is written._
    `roadsnitch_screens_popup_write` records the popup when it builds the bytes.
    If `DashLink.sendScreen` then fails with the link still up, or the dash
    refuses the screen (a receipt with an error status is only logged), the
    popup that was to be taken away stays on the dash until another one is due
    or the link reconnects. A page whose write failed is sent again with the
    next update (`pageDue`); nothing retries by itself. Whether such a failure
    happens at the bike is not known: popups have never been sent to it.
  - _Only comments keep null pointers out_ of most functions: `screens`, the key
    and the out-pointers are dereferenced unchecked. The callers comply today;
    Swift would let a nil `screens` through.
  - _No test runs the success path_ of `roadsnitch_validation_result` or
    `roadsnitch_kx_session_key`: a valid reply has to be encrypted, which this
    crate cannot do without a cipher as a dev-dependency (the protocol crate
    tests its side). The key exchange is not run under Miri either, RSA key
    generation being too slow there. Nothing asserts that every press the pages
    can ask for has a code in `PRESSES`: one that is missing becomes a press
    that does nothing.
  - `roadsnitch_screens_set_route` takes a time and distance left of 0 and 0 as
    unknown, so a known remainder that rounds to both drops the time from the
    header at the very end of a route.
  - `roadsnitch_kx_new` is called off the main actor (`Task.detached`); the
    crate has no shared state today, and would need care if it grew any.
  - _From round 2, run against the real interface:_ a wrong session key passes
    `SessionKey::validation_result` about 1 time in 256, since any reply that
    decrypts to something starting with the OK byte is taken (the no-padding
    fallback); what the dash's reply holds beyond that byte and the increment is
    not known, so there is nothing more to check it against. Empty names give
    screens of shapes never seen on the bike: a shortcut with no title sends a
    second line alone, a playlist with no name sends "2 of 3" alone,
    `set_problem` with one line sends one line and no icon. Control and
    direction-changing characters in a title or name go to the dash as they are.
    `DashLink.session` writes the page whatever the display capability says, and
    `setup_writes_with` never looks at the screens bit. CI builds the library
    but runs neither the tests nor Miri.
- **Review loop over the phone's navigation and Spotify code (2026-12-23):
  INCOMPLETE after 3 rounds: the last still found real problems, most of them in
  the fixes of the round before.** Found by reading, not fixed, each needing the
  rider's call or a run on the phone:
  - _Places are kept on the phone for good._ The names of places routed to,
    starred or saved stay in UserDefaults, which Google's terms do not allow.
  - _The player Spotify's servers report may not be this phone._
    `SpotifyController.readPlayer` takes any active device of the account as
    "Spotify is running": with Spotify playing on a computer at home, the dash
    shows that track, a press pauses or skips that device, and `closed` is
    cleared, which lets a later press reach iOS's toggle. `listedPhone` takes
    the first phone on the account. Fixing it means reading the device the
    player reports and comparing it with this phone, which needs a look at what
    Spotify reports for it. Left alone on 2026-12-23 at the user's word: a very
    niche case. Found by reading; not seen in a log.
  - _A new Google key saved over another in the same run_ leaves search and
    routes on the old one until the app is restarted (`provide`); the status
    says to restart.
  - Unverified, need the SDK's headers or the phone: whether Google's route
    callback can report a failed route with no error (`request` reads only the
    error; the phone would say "Route ready" and the dash stay on "Finding a
    route"); whether App Remote sends the player's state on subscribing (if not,
    the dash shows the last track as "Paused" until it changes); whether
    Spotify's player answer for a podcast or an advert has an empty item (it
    would read as "not running"; `SpotifyWebAPI.player` asks for tracks only);
    whether `openAndPlay`, which can wait two `listingWait`s, outlasts the
    background time iOS gives (`authorizeWait` was set by that limit); whether a
    position asked for from the background for the weather page arrives within
    `GoogleNavigation.freshWait`; and that the resume owed to a paused ride
    (`AppModel.pausedForBike`) is lost if iOS ends the app during the stop.
  - _From round 2, by reading:_ the waits a press starts (`heardStarting`, the
    listing loops in `viaSystem` and `play`) hold no background task, so if iOS
    suspends the app in the middle the dash keeps "Starting Spotify...", the
    next press is dropped as "ignored while Spotify starts", and a playlist
    being started leaves the volume at zero until the app next runs; whether iOS
    does suspend it there is not known. "Open Spotify on phone, then press play"
    lets the press through only when Spotify's servers report a player with a
    track, which a Spotify just opened and idle may not have (`readPlayer`);
    asking for the device list (`listedPhone`) would answer that. The pause for
    a gone bike is one toggle and does not look at `starting` or a pick under
    way, either of which can start the music after it. A retry toggle in
    `heardStarting` does not look at the headphones again. A route retry that
    iOS suspends (`request`) can finish at the next wake, however long after.
    `freshLocation` reads `CLLocationManager.location` with no delegate set, on
    the belief that the property follows the updates. Two picks overlapping: the
    first one's volume comes back while the second is still starting Spotify.
  - _From round 3, by reading:_ a blip of the dash link pauses the music and
    plays it again about a second later, since coming back takes longer than
    `AppModel.ignitionGrace` to be ready (a fix that took a dash being set up
    for back was taken out again: it was checked once, did not cover the
    discovery before setup, and a setup that then failed left the music
    playing); and the resume is lost if the pause has not yet silenced the audio
    when the dash is ready. Options: a longer grace, if the app stays awake that
    long after a disconnect, which is not known. A failed token renewal
    (`didFailWith`) still sends every press waiting on it through iOS together.
    `handoffAnswer` reads the handoff's number only once `playOnPhoneWhenListed`
    is done, so an authorization begun in between is answered early. A press
    that finds Spotify being started (`SpotifyController.launching`) is dropped
    with a log line and nothing on the dash. To see on the phone after the
    settings rewrite: that a pushed settings page follows what changes under it
    (the scan list filling, "Save key" enabling as the key is typed).
- **Headphones required, and music following the ignition: seen on the simulator
  (2026-12-23).** Two switches under "Riding" in the settings, both on by
  default (`AppModel.requireHeadphones`, `AppModel.ignitionMusic`). Build 102
  has both. Seen on the simulator with its computer's Bluetooth switched off and
  on (log, 2026-12-23): the music paused 3 s after the disconnect and played
  again when the dash was ready, with the phone left alone. The headphones half
  too (same log): on the speaker a play press was refused and the dash was sent
  "Connect headphones"; with AirPods connected the route read as theirs and, by
  the rider's account, presses went through. Neither half has been tried at the
  bike, and the silenced voice and a helmet headset not at all. Stopping the
  simulator does not test the pause: it keeps the link and withdraws its
  services, which is not what `DashLink.onLost` follows (a change to follow that
  too was made and taken back at the rider's word, since a bike drops the link).
  Headphones: a dash press that would start music into silence is refused while
  sound would leave by the phone's own speakers (`AudioOutput.headphones`, read
  from the audio route, which is not changed), and the music page says "Connect
  headphones"; Google's voice is kept silent then too
  (`GoogleNavigation.silenced`), while the dash's voice button still shows what
  the rider chose. The phone's own buttons are not held to it. A playlist picked
  while refused is not remembered: the next play press resumes what played
  before. Ignition: `DashLink.onLost` pauses playing music once the dash has
  been gone for `AppModel.ignitionGrace`, and `onReady` plays it again if that
  pause was ours, nothing plays, and headphones are there. Guesses to check on
  the phone: that a helmet headset reports as something other than the built-in
  speaker; and that walking out of the bike's range, which looks the same as
  ignition off, pausing the music is acceptable. The pause is a toggle, sent
  only when audio is heard and Spotify is known to be playing
  (`SpotifyController.paused`): if that state is stale the pause is skipped, or
  goes to whatever is heard.

- **Weather page: seen on the simulator, not at the bike (2026-12-23).** A third
  main-menu item (`pages::Item::Weather`, `weather::Weather`) showing now and
  the hours of `WeatherSource.ahead`, one per screen, from Open-Meteo. Verified:
  the page model and the C interface by tests and Miri; Open-Meteo's answer
  shape by one request made by hand. Build 102 has it, and the rider reports it
  working on the simulator. Not verified: anything on the bike, whether the
  TFT's font draws "°", whether the weather icons look as their names say, and
  whether a fetch started by a press completes while the phone is locked. Known
  gaps: without a route the position is asked for again at the press
  (`GoogleNavigation.freshLocation`, written after build 102 and never run:
  before it the page used wherever the phone was when the app was last on
  screen), and without a Google key iOS is only asked for "While Using" location
  (2026-12-26, unbuilt), so an app iOS started in the background, never opened
  since, may not know where it is; the page for the phone's own position is
  headed "Weather" with no place name (naming it needs reverse geocoding, not
  done); the unit follows the phone's region, with no setting; the page has no
  refresh button, it is left and opened again. Open-Meteo's terms (read
  2026-12-22): free for non-commercial use, about 10,000 calls a day per
  address, credit required (it is in the settings and the README), no uptime
  promise. If the app ever earns money, that tier no longer applies. Declined:
  reading the weather out as the official app does (the rider did not want a
  second voice).

- **Dash replacement pending:** the TFT is due for a warranty replacement. A new
  unit could change firmware and behaviour; re-check findings after it is
  swapped.
- **Declined: iPhone PWA.** Safari has no Web Bluetooth, and Bluefy only works
  while on screen, so it would die as soon as the phone is locked.
- **Music source depends on the bridge.** ESP32 route: Apple Media Service
  (AMS), the BLE service iOS offers accessories, gives title, artist and play
  state and takes play/pause/next/volume commands, independent of which device
  plays the audio. Confirmed in the desk test with Spotify on AirPods (phase
  05); a helmet intercom is the same case. iPhone-app route: iOS does not expose
  other apps' now-playing info, so Spotify needs its own adapter via the Spotify
  iOS SDK (App Remote). Spotify Web API works from either but needs internet,
  and Premium for control; fallback only.
- **Hardware on hand:** the iPhone and a ThinkPad T14 laptop (portable, has
  Bluetooth); no ESP32 or nRF52840 dongle. The T14 can stand in for the ESP32 at
  the bike (BLE central to the dash) and at the desk (AMS client to the iPhone).
  A desktop with a BLE adapter is at home and but cannot reach the bike.
- **App colour scheme: Tokyo Night, seen by nobody yet (2026-12-20).** The rider
  chose it and took the recommendations: the "night" variant, dark always
  (`Theme.swift`, `themed()`); the log screen coloured per kind of line
  (`Theme.log`); the dash's own colours (`PALETTE` in `roadsnitch-proto`) left
  alone until looked at on the TFT in daylight; Google's route map left on its
  own day and night colours. Applied to the main screen, the log, the route
  map's bars and the place search. Not applied yet: `Theme.green` and
  `Theme.yellow` for good and failing statuses, which are plain strings today.
  Compiled on CI only; how the two-level `foregroundStyle` reads on buttons and
  section headers is a guess.
- **Place search through Google, written and unseen (2026-12-20).** The rider
  found Apple's map on the search screen out of date. With a Google key,
  `PlaceSearch` now asks Places API (New) Text Search over HTTPS (no new
  dependency), sending the key with the `X-Ios-Bundle-Identifier` header so an
  iOS-restricted key is accepted, and the screen draws Google's map
  (`NavigationMap`); Google's terms keep its places on its own map. It falls
  back to Apple's search and map, with a note in the results, when there is no
  key, Google answers anything but 200 (Places API (New) not enabled on the
  key), or `PlaceSearch.dailyLimit` Google searches were made that day.
  Unverified: that the request is accepted at all with the rider's key and
  restriction; the free amount (Google's pages said 5,000 Text Search Pro
  requests a month, on pages mixing old and new price lists, not a dated sheet);
  that showing the map costs nothing; the field mask's billing tier. Each pause
  in typing is one billed request; autocomplete sessions would be cheaper per
  destination and are not used.
- **The map is the app's main page now, unseen (2026-12-20).**
  `NavigationScreen` is the root view; the old settings list became
  `SettingsScreen` (a sheet behind a gear button, with a Developer section for
  the simulated drive, the demo route and the log). Over the map: a motorcycle
  symbol in the search bar, green while the bike is connected and red while not
  (`DashLink.ready`; the rider chose it over text chips, and asked that
  navigation say nothing while all is well, so `GoogleNavigation.status` now
  holds only waits and problems), a music bar with one play/pause button while
  nothing else needs the bottom of the screen, shrinking to a round button while
  guiding, and Home and Work (`GoogleNavigation.Shortcut`, kept in UserDefaults
  under `nav-shortcuts`): tapping a set one routes straight to the preview, an
  unset one starts a search whose picked place is saved, and the settings can
  set, change or clear them. Without a Google key in use the page shows a plain
  screen pointing at the settings, since Google's map cannot be made before its
  key is given. A tap on the music bar opens it out into a card with a larger
  cover, the playlist's name and previous, play/pause and next
  (`NavigationScreen.musicOpen`); a tap on its upper part or on the map closes
  it. The round button shown while guiding stays a plain play/pause toggle by
  choice, and picking a playlist from the phone was offered and left out.
  Google's compass is kept clear of the top bars by naming every covered edge in
  `GMSMapView.padding` with the map's own safe-area adjustment turned off
  (`paddingAdjustmentBehavior`), unseen. The track's cover is shown on the music
  bar and behind the round play/pause button (`SpotifyController.art`), fetched
  from the Spotify app (`imageAPI`, written from memory of the SDK and unseen
  working) or from the Web API's album images. While guiding, the map view now
  ends just behind the route card's top edge: twice the rider's arrow sat hidden
  behind the card although `GMSMapView.padding` named the card's height, so
  padding alone does not move Google's following camera enough; whether this
  cures it is unseen. Open points: there is no Spotify-connected indicator (the
  controller has no single trustworthy flag for it); the settings screen keeps
  standard-size rows; location now runs whenever the app is in front with a key
  (stopped on backgrounding when no route runs).
- **Shapes on the phone (the rider's call, 2026-12-22):** what is pressed is a
  pill, or a circle when it holds one icon; what holds content (the bottom
  cards, the search dropdown, the opened music card) is a rounded rectangle.
  `NavigationScreen` was changed to that, unseen. `SettingsScreen` and
  `FavoritesSheet` were not looked at for it.
- **Setup for other people is in the README, unproven (2026-12-22).** The rider
  chose a README section over a setup page in the app. It is written from this
  project's own notes of one install; nobody else has followed it. Guesses in
  it: that every rider needs their own Spotify developer app (the bundle ID
  differs per Apple ID; whether Spotify checks it for the web fallback too was
  not tested), that SideStore's own instructions are enough for the first
  install (ours needed a pairing file, a local VPN profile and several retries),
  and that the dash can be scanned for while it shows "proceeding". The app
  takes the Spotify client ID from a field in its settings only
  (`SpotifyController.ownClientID`, read at launch; no build carries one since
  2026-12-23, unbuilt), and has a music page when there is no Google key
  (`NavigationScreen.setup`), both unbuilt and unseen. Since 2026-12-26
  (unbuilt) the dash's menu has no Navigation without a key
  (`Pages::set_navigation`), and the music page says "Set up Spotify" until
  there is a session and a track. Neither can be seen on the rider's own phone,
  which has both set up.
- **Dash navigation: places, time left and turn popups; seen on the simulator,
  not at the bike.** Built in `roadsnitch_features::navigation`, `places` and
  `pages`. The rider ran build 89 against the simulator (2026-12-22) and
  reported all of this working as intended: the four rows and both lists, a
  route started from the dash with the app open and with the phone locked, the
  time left on the guidance line, the turn popup over the music page, play and
  pause by long press down during guidance, favourites on the phone, the pill
  shapes and the screen staying on. Which location permission was in effect for
  the locked start was not noted. What follows is what the bike can still
  disagree with.
  - _Places._ Without a route the navigation page offers Home and Work, each a
    row that starts a route, then Favorites and Recents, each a row that opens
    its list (`roadsnitch_features::places`, the rider's layout, 2026-12-22). No
    cap on either list on the dash (the rider's call): all starred places and
    every recent place kept (`recentCount`). The four rows carry no "1 of 4"
    (the rider's call); the lists do. A route started there guides as soon as it
    is found (`GoogleNavigation.start(to:fromDash:)`), skipping the phone's
    preview. The dash says "Finding a route" and then why not, if not
    (`navigation::Notice`). Believed, not tried: iOS only lets an app begin
    location updates from the background with "Always" permission, so with the
    phone locked this needs it. The app asks for it (`requestLocation`, usage
    text in `project.yml`) and the dash says "No position / Set location to
    Always" when a locked start finds none. Each start counts against the daily
    limit. The icons used (favourite place, search for the recents, loading) are
    known by name only, not by sight; the dash has none for home, work or a
    history.
  - _Favorites on the phone._ A star on the place card saves or removes one
    (`GoogleNavigation.favorites`, UserDefaults `nav-favorites`), and a star
    beside Home and Work opens them in big rows (`FavoritesSheet`). The phone's
    recents stay two under the search bar. Not built: reordering or renaming a
    favourite.
  - _Time left._ The guidance line reads "350 m (25 min, 11 km)". The rider
    asked for a second line; it is one line because the screen has an icon, the
    TFT refused a menu screen with an icon and two lines, and the official app's
    live screens also come only as icon plus one line or two lines without icon.
    Not known: how many characters the TFT's line shows, so the bracket may be
    cut off. Plain ASCII because the TFT's font was not looked at.
  - _Turn popups._ Within `POPUP_WITHIN_M` of a manoeuvre, on any page but
    navigation's, a popup shows its icon, distance and road
    (`roadsnitch_screens_popup_write`), in the shape of the official app's
    manoeuvre popup; "straight on" and "depart" get none. Off switch in the
    settings (`AppModel.turnPopups`). Popups have never been sent to the bike.
    Not known: whether the dash draws them, where, whether they show while the
    dash is on its own screens, and whether an update every 10 m near the turn
    is too much.
  - _Back on "Finding a route" calls it off (build 102; the rider reports it
    working on the simulator, 2026-12-23)._ The press ends the route as the
    confirmed end does (`Pages::press`), and `GoogleNavigation.asked` makes an
    answer from Google that arrives afterwards be ignored. The destination was
    already set, so it still counts against the day's limit.
  - _The right button turns Google's voice off and on (build 102; the rider
    reports it working on the simulator, 2026-12-23)._ The rider's choice for
    the guidance page's right button (`navigation::Press::ToggleVoice`,
    `RS_PRESS_TOGGLE_VOICE`): it flips `GoogleNavigation.muted`, the same
    setting as the phone's speaker button, and shows the volume-up icon while
    the voice is on and the negative cross while it is off. A press from the
    dash is also said in a popup for `DashLink.voiceNotice`
    (`navigation::voice_popup`). The icons are known by the official app's names
    only (LIVE_VOLUME_UP, VOLUME_STATIC, VOLUME_LEVEL_0): what the TFT draws for
    them, and whether it takes a popup with a volume icon, is for the bike.
  - _Repeat, declined._ Builds 92 to 98 had the right button speak the step
    through iOS's voice, since Google's reference lists no call to replay its
    own prompt (`GMSNavigator`, read 2026-12-22). The rider did not like the
    different voice, and when the repeat and one of Google's prompts overlapped,
    the music and Google's voice stayed at the lowered volume. The official
    app's repeat is its own synthesizer too (`NavigationActivePage`), which
    matches only because all its directions are. Do not bring back a second
    voice. Untried idea for Google's own: switch `GMSNavigator.isGuidanceActive`
    off and on again, which may make it announce the current step as it does
    when guidance starts; a guess.
  - _Google's voice and the music: leave the audio session alone._ Google's
    navigation lowers the music under its directions by itself. The phone's log
    from build 98 shows the app's session at `.playback` with options 19 (mix,
    duck, interrupt spoken audio) during guidance. A report that it did not was
    mistaken, and the change made on it, switching the session to `.voicePrompt`
    with `.duckOthers` while guiding, was refused by iOS anyway (OSStatus
    560557684, twice in that log) and is reverted.
  - _The guidance screen's rows._ The distance to the manoeuvre is alone under
    the icon and the time left leads the header, "25 min, Main St" (the rider's
    wish for the distance on its own row); the kilometres left are not on the
    dash. A second row under the icon is not possible: build 94 had a test
    switch that sent one, and at the bike (2026-12-22) the TFT did not draw the
    screen at all and stayed on the "Finding a route" screen before it. So a
    live screen with an icon and two lines is refused like the menu screen of
    that shape; the switch and the layout are removed. The rider is not fond of
    the time in the header, since it costs a long street its end, and is keeping
    it for now to decide later (2026-12-22). The alternatives discussed: the
    street alone in the header with the time left only on the phone, or the time
    and distance left in the header with the street only in the turn popup. Not
    reported from that session: whether the one-row screen, the popups and the
    places drew.
- **Wanted: a place shared from Google Maps opens in the app (the rider's yes,
  2026-12-22; not started).** Pick a place in Google Maps, share it, and
  RoadSnitch shows that place's card, as close as we get to the rider's saved
  Google places (there is no API for those). Agreed order:
  1. _Paste first._ A button that takes a copied link from the pasteboard
     (`UIPasteControl` avoids the paste prompt), follows the short link's
     redirect to the long Google Maps address, and reads the place's name and
     coordinates out of it; then the place card that search already makes. If an
     address cannot be read, search for the shared name with `PlaceSearch`.
     Nothing is billed until Directions.
  2. _Then a share extension_, so RoadSnitch is in the share sheet. Unknown:
     whether SideStore on a free Apple account keeps an extension (each uses an
     app ID, and it can strip them), and how the extension hands the link to the
     app. Not verified: what Google Maps on the iPhone actually shares (taken to
     be a `maps.app.goo.gl` link with the name), whether its Share opens the
     system sheet, and the long address's format, which Google does not
     document. Check the first two on the phone before writing anything.
- **Stand-in position for screenshots, unseen working.** The Developer toggle
  `GoogleNavigation.elsewhere` makes the app act as if the phone were at
  `standIn`: `lastLocation` returns it (map camera, search bias), a route is
  asked for from it through Google's `locationSimulator.simulateLocation(at:)`
  (written from memory of the SDK), the map's own position dot is hidden before
  a route, and recents are neither shown nor added to. Not hidden: the Home and
  Work shortcuts still route to the saved places, and the log still names
  places. Unknown: whether the real position shows on the map again after a
  route ends (the dot is hidden then, but this was not looked at), and whether
  two-wheeler routes exist at the stand-in.
- **Design rule from the rider (2026-12-20): the phone screens are used on the
  bike, in riding gloves, at a stop**, with the phone in a mount or pulled out
  of a jacket; never while moving. `NavigationScreen` was resized for it
  (`target`, `gap`): every tap target at least that size and that far apart,
  main actions as bars low on the screen (Directions, Start), the way out as a
  separate square at the left (Close, Cancel) or a red Exit apart from anything
  else, larger text for the time left and place names. The sizes are a first
  guess, unseen in gloves. Not done under this rule: the settings screen
  (`SettingsScreen`) keeps standard list rows; the search still needs typing,
  which the rider chose to keep; the map still needs pinch and drag to move,
  with no zoom buttons;
- **Navigation is one screen now, unseen (2026-12-20).** The rider's main
  complaint about the first versions was the separate search and route pages.
  `NavigationScreen.swift` replaces `PlaceSearchView`, `RouteMapScreen` and the
  two map wrappers with one screen and one Google map (`NavigationMap`): search
  with a dropdown and pins, a route preview with Start and Cancel, then guidance
  with Exit and an overview button, all in place. Notes for whoever continues:
  the map only takes the navigation session once a route exists
  (`GoogleNavigation.show`), so before the first route it is a plain Google map;
  it is forced to night colours once routed (`lightingMode = .lowLight`),
  because the rider prefers the dark look the plain map has under the app's dark
  scheme, and whether the two darks match is unseen; with Apple's search in use
  (no Places access) results are listed but not pinned, to keep another
  provider's places off Google's map; Exit and Cancel return to the search on
  the same screen. The riding view was then modelled on the rider's screenshot
  of Google Maps: Google's footer and re-centre button are hidden, and the
  screen draws its own card (time left in green, distance and arrival, Start or
  a red Exit pill) from `GoogleNavigation.remaining`, with round buttons down
  the right for overview/follow and for muting the voice (`muted`). The turn
  banner stays off, since the dash shows the turn. Routing at once from a
  dropdown choice was tried and declined by the rider the same day (Google Maps
  does not do it): every pick selects the place, moves the map in on it
  (`NavigationScreen.pickSpan`), and waits for the "Route to" button. A route
  asked for seconds after launch failed with `GMSNavigator` error 9, taken to be
  location unavailable (the enum was not looked up in the SDK's headers);
  `GoogleNavigation.request` now starts Google's location provider with the
  request and retries while that error comes back.
- **Route map and place search: what is still not known (2026-12-20).** Both now
  live in `NavigationScreen`; how they came about is in `git log`. Left open
  from that work:
  - After a simulated drive ends (`GoogleNavigation.simulateDrive`), Google
    keeps the simulated position, so the next route starts from there.
  - The rider heard voice guidance after ending a route (`GoogleNavigation.stop`
    ran, per the log); whether that was one prompt finishing or new ones is not
    established.
  - A map created with no size and no camera stayed blank until touched; it is
    now made screen-sized and looking at the rider (`NavigationMap`), and which
    of the two fixed it is not known.
  - Setting the destination is the billed step, so a cancelled preview costs
    one. Whether showing the map bills separately is not known.
  - How the screen behaves when the app is reopened mid-route has not been
    looked at.
  - Without Places access the search falls back to `MKLocalSearch` per pause in
    typing; its result quality for half-typed names is unseen.
- **Google navigation built, not yet run on the phone (2026-12-20).**
  `GoogleNavigation` (Navigation SDK 11.4.0, headless session) and `PlaceSearch`
  (MapKit) compile on CI; nothing has been seen working. Check on the phone: the
  key is accepted (its iOS restriction must list the bundle ID SideStore signs
  with, shown under Build), Google's terms dialog appears even though the search
  screen closes as it opens, a route starts, guidance keeps going with the phone
  locked (when-in-use location plus the `location` background mode), and the
  voice prompts mix with Spotify. Our guesses: which way the dash draws each
  roundabout and U-turn icon (`GoogleNavigation.dash`), `simpleRoadName` as the
  header, unsided ramps shown as straight on. Not built from the plan:
  favourites, the share sheet from Google Maps, a route preview with
  alternatives, switching the dash to navigation when a route starts, and Google
  attribution on the dash (only the phone's settings name Google). The demo
  route and Google guidance can run at once and both draw on the dash.
- **"Starting Spotify..." unverified at the bike.** Seen on the simulator
  (2026-12-20). Not checked: how the bike's TFT renders it and "Open Spotify on
  phone", and that opening Spotify by hand then lets the next press through.
- **Background play may not start Spotify while guidance runs.** 2026-12-20,
  phone locked, Google guidance on, Spotify not running: two presses sent "play"
  through iOS (`MediaRemote`) and Spotify never showed up on its servers; with
  the app on screen the Connect handoff started it at once. Guess, unverified:
  the Navigation SDK's voice-guidance audio makes RoadSnitch the app iOS sends
  play to. Or Apple Music, then still installed, took the play. Retest now that
  a toggle starts a closed Spotify: guidance on versus off.
- **Navigation fallbacks if Google cuts the key.** Google's terms forbid the
  dash use (see "Google's terms" in `docs/plan/07-iphone-app.md`). Fallbacks,
  not researched to the end: Apple MapKit directions with our own guidance (the
  Apple Maps clauses of the developer agreement not read in full), or Ferrostar
  with a self-hosted Valhalla. Notifications look feasible separately: ANCS is
  available to a separate BLE device such as an ESP32.
- **Single pairing slot on the TFT.** Our bridge replaces the official app
  rather than running beside it: pairing it means "Reset Bluetooth pairing" on
  the dash, and going back to the official app means resetting again. The bridge
  must persist its session key (per bike MAC) across restarts, or every power
  cycle would need a reset. During development, expect a reset each time we
  switch between the official app and our own client. Unknown: whether the reset
  also clears the TFT's classic Bluetooth pairing with the helmet intercom or
  phone audio.
- **Protocol crate tests check our reading of the protocol, not the dash.** Byte
  layouts in its tests were written by hand from `docs/protocol.md`; only the
  CRC has an outside reference (the CRC-16/ARC catalogue check value). The field
  tests at the bike are the real check.
- **`ams` auto-confirms every pairing request while it runs.** It registers as
  BlueZ's default agent and accepts any incoming pairing (printing the code) so
  the iPhone can pair without a desktop prompt. Fine for a desk test; a real
  bridge must pair only on a deliberate rider action.
- **AMS advertising and naming.** `ams` solicits the AMS UUID and names itself
  "roadsnitch", but iOS lists it under the adapter's own name (the T14's
  hostname) once known; a real bridge should set its GAP device name. iOS only
  showed it under Other Devices after a Bluetooth off/on on the iPhone, twice;
  unclear whether a fresh accessory needs that. Service Changed is not watched,
  though the spec says AMS can come and go.
- **Bridge board: LE-only chips, and not the C3.** The box needs LE-only
  behaviour toward the iPhone: in the AMS desk test a dual-mode T14 got
  reconnected without its LE services resolving, so AMS was never found. The
  ESP32-S3 in use does this well. `roadsnitch-proto` also builds for the C6
  (`riscv32imac-unknown-none-elf`), but not for the C3
  (`riscv32imc-unknown-none-elf`): crypto-bigint (via rsa) uses
  `alloc::sync::Arc`, which Rust provides only on targets with atomics.
- **The dash's RSA-1024 on the ESP32-S3 (measured 2026-12-30).** Thirteen runs
  with Bluetooth off, `opt-level = "s"`: a key pair took 2.2 to 7.3 seconds, 3.2
  in the middle, and decrypting an answer 0.41. It used about 12 KB of stack,
  more than the main task has, and little heap. It holds one core long enough to
  set off the task watchdog's warning, so it needs a thread of its own. It runs
  once per pairing, not on reconnecting. Not measured with Bluetooth busy; and
  the dash may not wait that long, though the key pair can be made before
  connecting to it.
- **ESP32 box started; the board arrived (2026-12-30, phase 06).** The user
  chose the iPhone app route (phase 07). The box would add what an app cannot:
  any player's now-playing via AMS, notifications and caller names via ANCS, and
  playback that does not depend on Spotify's SDK staying connected. Untested but
  desk-testable with `roadsnitch-linux ams`: whether AMS play resumes Spotify
  after it has been idle for a long time or closed by iOS. If built later, the
  app would feed navigation to the box, since the dash has one key slot.
- **The box cannot choose which closed app the iPhone starts.** AMS has no way
  to name one. Seen on the desk (2026-12-30) with Spotify swiped away:
  play/pause started nothing in the minutes the log ran on; Play woke another
  player (Streamyfin), which closed again six seconds later. One try each. Not
  tested: Spotify left paused in the background, and whether swiping it away is
  why it was passed over.
- **Notifications need a second Allow on the iPhone.** It asks once the box
  subscribes to them, apart from the pairing prompt. Until it is allowed ANCS is
  offered and the subscription succeeds, but nothing arrives, so the box cannot
  tell that state from a quiet phone. Seen on the desk (2026-12-30).
- **What Google Maps tells the box (desk, 2026-12-30).** One simulated drive,
  phone locked, Live Activities off, about 29 km/h. Each turn was one
  notification of category Location, title "Navigation Guidance", and a message
  such as "Turn right onto W 42nd St" or "Head toward 6th Ave". No distance,
  arrival time or lane, and no updates while approaching. It came about 230 m
  before the one turn that was measured, and was removed around the turn. A
  missed turn was followed by new directions. Standing still after Start,
  nothing came for over a minute; the first instruction came 2 s after moving
  off, but its turn was close by, so whether moving or nearness brought it is
  not known. Not tested: a first turn far away, long straights, highway speed,
  roundabouts, other languages, Live Activities on while moving.
- **The box without the app: why it is paused, and what was considered
  (2026-12-30).** The rider wants the app's navigation (distance, countdown,
  arrival, first instruction) and no app; calls and messages alone are not worth
  a box. None of the following was tried.
  - _Box on the iPhone's hotspot, asking Google itself, with GPS._ Declined by
    the rider: the hotspot costs phone battery. A SIM on the box means a data
    plan.
  - _GPS and a street map on the box,_ matching the street in Google's
    notification to work out the distance. No key or internet, but no arrival
    time, and unnamed roads and roundabouts would fail. The best one left.
  - _Apple Maps or Waze,_ whose notifications may include distances. Cheapest to
    check; the box logs the text of Google Maps only (`MAPS`).
  - _A Shortcut that puts a route in a notification._ Needs GPS on the box and a
    routing service.
  - _Live Activities._ Apple forwards them to accessories only in the EU and
    through a companion app. _CarPlay_ is out of this board's reach.
- **Driving Google Maps from the desk.** `pymobiledevice3` replays a GPX file as
  the iPhone's location over USB (`remote tunneld` as root,
  `mounter auto-mount`, then `developer dvt simulate-location play`; Developer
  Mode on). Hold the start with `set` in one session and leave it running under
  `play`.
- **Calls from the box: not tried.** An incoming Messenger call arrives as
  `IncomingCall` with a title. ANCS also has a positive and a negative action
  per notification, which could be accept and decline from the handlebar;
  whether Messenger offers them is not known.
- **The box pairs with any phone that asks.** It has no screen or pairing
  button, and is findable whenever no phone is connected. Fine on the desk; on
  the bike, pairing should need a deliberate act such as holding a button.
- **The box and the app compete for the dash.** It takes one connection and
  holds one key, so whichever paired last has it. The other is refused; the box
  then tries again every `REFUSED_RETRY`, each time taking the connection for a
  moment. Until the two work together, unplug the box when riding with the app.
- **`box/Cargo.lock` holds `libc` at 0.2.191.** 0.2.192 no longer declares
  `flock` for ESP-IDF, which fails the build of `esp-idf-sys` 0.39.0
  (esp-rs/esp-idf issue 673). `rustix` 1.1.7 needs that newer `libc`, so it is
  held at 1.1.6. A plain `cargo update` in `box/` brings the failure back until
  a fixed `esp-idf-sys` is out.
- **Music buttons re-laid, unverified at the bike (2026-12-20).** The rider's
  layout: left = previous track, right = next, up/down = volume, long press down
  = play/pause (`music::press`). Unverified: that the bike sends VOLUME MUTE
  (function 7) for a long press down, which the official app's tutorial says and
  only the simulator has sent; if it does not, the handlebar has no play/pause,
  and the fallback is left = play/pause again. Also unverified: that Spotify
  takes "previous" as back to the track's start first and the track before on a
  second press, on each route (App Remote, iOS's command, the Web API, which is
  reported to always skip back); `LIVE_RETRY` as the left button's glyph (no
  previous-track icon is known); and the paused state, which the screen now
  shows only as "Paused" in place of the artist (`SpotifyController.publish`),
  since no button draws it.
- **The app still has its own copy of the dash session.** The order of steps
  (secure, capability, subscribe, assign) is shared in
  `roadsnitch_proto::session`, used by the box and `roadsnitch-linux`;
  `DashLink.swift` (`session`, `secure`, `pair`, `assign`) is to follow once the
  shared one has worked at the bike. It needs bindings in `roadsnitch-ffi`, and
  another test at the bike.
- **`roadsnitch-linux pair` and `show` not run since they moved to the shared
  session (2026-12-30).** They compile, and the session itself is tested and
  runs on the box, but the T14 was off, and one computer cannot be both the tool
  and the simulator. Run both from the T14 against the simulator.
- **iOS review loop (2 rounds) left these open.** Not fixed, LOW:
  `DashLink.session` can set a stale status (e.g. "Validating…") between a
  cancel and its next cancellation check; the `update` task is not tied to a
  session, and a failed update drops a queued `updateAgain` (so named since the
  redraw loop became `DashLink.update`; not re-checked against it);
  `willRestoreState` adopts a restored peripheral even when no dash is saved;
  `didDisconnect` calls `connect` while Bluetooth is off (harmless, `poweredOn`
  reconnects); Spotify's `didFailWith` after a successful authorization
  overwrites the status. Unverified, need the phone or the bike: whether iOS
  reports `didDisconnectPeripheral` when Bluetooth is switched off (the app now
  tears down on any non-powered-on state either way); whether "Reset Bluetooth
  pairing" on the dash drops the BLE link (a `needsRider` setup failure does not
  retry by itself, so if it does not, the rider must toggle Bluetooth or
  force-quit and relaunch the app; bringing the app forward does not restart
  setup); whether the dash cares that screen request IDs keep counting across
  reconnects (`RsScreens` lives for the app's lifetime, the Linux tool starts
  each connection at 0); whether App Remote always answers a `connect`
  (`SpotifyController.answerTimeout` is a chosen value, not measured; a failure
  from an attempt the watchdog gave up on, arriving while a newer one is in
  flight, is still taken as the newer one's); whether a jetsam-killed app is
  relaunched in time by state restoration.
- **SideStore: a LAN loopback at home, WireGuard away; 7-day refresh unseen.**
  SideStore 0.7.0-alpha (iloader's "SideStore (Stable)", iOS 27.2), 2026-12-20.
  LocalDevVPN, the VPN its docs ask for, was pulled from the App Store around
  2026-12-10 (its README), so the WireGuard route is the only one on a free
  Apple ID. What made it work, from SideStore's help server as quoted in
  SideStore issue #1826:
  - WireGuard tunnel from Settings → User Customizations → Export WireGuard
    Config (`127.0.0.1:51820`, allowed `10.7.0.1/32`);
  - User Customizations → EMProxy (WireGuard) Server on, restart SideStore, then
    Developer Options → Start EMProxy. Without EMProxy the tunnel sends and
    never receives, and refreshes fail with `DeviceEndpointNotInitialized`;
  - Connection Config: Use Local VPN off, Device IP `10.7.0.1`.

  Sign-in then failed twice: `-45063` with on-device anisette, then an HTTP 503
  from Apple. Fixed by the docs' "Login Errors" steps (on-device anisette off,
  server "SideStore (new)", auto rotation off, Remote Server Sync, reset
  `adi.pb`) plus, from user guide issue #1790, Client Info
  `<MacBookPro13,3> <Mac OS X;26.6;25F84> <com.apple.AuthKit/1 (com.apple.akd/1.0)>`
  instead of the synced `10.12.6;16G29`.

  RoadSnitch then installed through SideStore's My Apps → +. EMProxy seems to
  stop while SideStore is in the background (a guess from having to force-quit
  SideStore, Start EMProxy and toggle the VPN before every refresh), so that
  route is now only the fallback away from home.

  At home (2026-12-20) refreshes go without any VPN on the phone, after Lan
  Tian's "Using SideStore without StosVPN across your LAN": the router has a
  static route for `10.7.0.1/32` to a Linux host on the wired network, and that
  host swaps source and destination of each packet to `10.7.0.1` and sends it
  back, so the phone reaches its own device services. One nftables rule in a
  `filter` chain at priority `raw`
  (`ip daddr 10.7.0.1 ip daddr set ip saddr ip saddr set 10.7.0.1 notrack`; the
  write-up's `nat` chain at -350 is refused on the host's kernel), with
  `ip_forward` on and ICMP redirects off. Seen working across VLANs: from
  another machine on the Wi-Fi, ping and TCP to `10.7.0.1` come back from
  `10.7.0.1`; then SideStore's Health Check and refresh worked with WireGuard
  off and Tailscale on. Not yet seen: a 7-day refresh. Remove the route and the
  host rule when sideloading is no longer needed. iloader notes: the default
  anisette server (`mac-ani.jkcoxson.com`) returned 502, "iloader"
  (`ani.iloader.app`) worked; the first USB cable was charge-only.

- **Spotify's direct link (App Remote) only comes up after a handoff.** In the
  phone's log of 2026-12-20, every one of the day's connections followed
  RoadSnitch opening Spotify in front (Connect Spotify, or the play handoff),
  including handoffs whose token request failed, and every attempt made without
  one failed with "Connection attempt failed", also while Spotify was playing. A
  link that was up ended with "Connection terminated" a minute or two after a
  pause, twice. Reading: Spotify accepts the link only once it has been brought
  to the front by the handoff and drops it when iOS suspends it, so nothing in
  the app can keep or restore it from the background; not confirmed against
  Spotify's documentation. Without the link the dash learnt of a press about a
  second late, from Spotify's servers. Instead of chasing the link, a toggle
  sent through iOS now shows the other state at once
  (`SpotifyController.viaSystem`) and the read-back corrects it; untested, and a
  read that comes back before Spotify's servers have the change would flip the
  state back and forth once. Next and previous still show their track a second
  late: the app cannot know it in advance. Seen working on build 44 on the
  simulator: two toggles drew 0.07 s and 0.10 s after the press, with no
  correction; the stale-state case was not tried. Not yet in a build, so not
  even compiled: the music page opened empty after a launch while Spotify was
  not playing, so the track last shown is now kept across launches
  (`SpotifyController.lastTrack`).
- **Messages on the dash: not wanted in the app (the rider, 2026-12-26), maybe
  on the ESP32 box, which can read them itself over ANCS.** So the test below
  will not be run, and the probe that listened for them was taken out of
  `DashLink` the same day (it is in build 118). What was learned (2026-12-20):
  Honda's FAQ for the official app says its iPhone version reads received
  messages aloud (and nothing more, "due to limitations of the iOS system"). iOS
  lets no app read another app's notifications, so the likely mechanism is the
  dash: an accessory can read them through Apple's notification service (ANCS),
  which fits the "Share System Notifications" switch iOS shows for the dash, and
  the dash would then hand them to the app. The CBR650R offers three services
  the Android app never names (`CC036C66-…`, `146A0176-…`, `E95A363A-…`, listed
  in `docs/protocol.md`), which is where that could happen. All of this is
  inference; nothing has been observed. The probe logged those services'
  characteristics and, once the session was ready, read the readable ones and
  subscribed to the notifying ones; it wrote nothing to them and left the
  firmware-update service alone. If messages do arrive there, the same path may
  carry calls with the caller's name.

  **The probe has heard something (read from the phone's log, 2026-12-22).** At
  the bike the dash notified on two of those characteristics, unasked:
  - `85569FA7-…` (service `CC036C66-…`): 20-odd values over an afternoon, each
    `08 00` and then 16 bytes that look random, no two alike. Mostly one at a
    time, minutes apart; once six within two seconds.
  - `2573CB1A-…` (service `146A0176-…`): one value, `02 00` and 16 such bytes,
    in the middle of a guided route.
  - `FE7964E8-…` reads as a single `00` on every connection.

  Not known: what triggers them or what they hold. Sixteen bytes is one AES
  block, so they may be encrypted, perhaps under the session key; a burst of six
  would fit several notifications arriving on the phone at once, which is what
  the messages lead predicts, but nothing ties them to one. Nobody noted what
  the phone was doing at those times. Next step if messages are taken up again:
  with the bike on and the log open, send the phone a message and see whether a
  value arrives with it; then try the session key on the 16 bytes. Earlier in
  this work the probe was called fruitless without the log having been read, and
  was nearly removed for it.

  2026-12-26, at the bike: `85569FA7-…` again, five `08 00` values within a
  minute and two more later; and `2573CB1A-…` twice within half a second, just
  after a connection, starting `03 00` and `09 00` this time. So the first byte
  varies on that one. Still nothing noted about what the phone was doing.

- **Answering or declining a call from the handlebar: not possible with the
  phone and bike alone (2026-12-20).** The rider asked for it. Everything below
  was tried during ringing Messenger calls; none with a cellular call. All test
  code is removed.
  - MediaRemote's toggle, play and pause from the app (build 45, simulator): iOS
    accepted each, gave it to Spotify, and the call rang on.
  - The private TelephonyUtilities framework (`TUCallCenter` `answerCall:`,
    build 47, simulator): the app ended about a second after each press and iOS
    relaunched it, three times in a row. Which step ended it is not known; the
    log line was lost with the app.
  - CallKit's public `CXCallController` with `CXAnswerCallAction` and
    `CXEndCallAction` for the identifier `CXCallObserver` reports (build 52,
    simulator): every request was refused with
    `com.apple.CallKit.error.requesttransaction` code 1, which CallKit's headers
    name `unentitled`. The call rang on and the app kept running.
  - A function left unclaimed at connect (build 51, CBR650R, VOLUME_MUTE skipped
    in the setup writes): the dash reported nothing for long-press down and did
    nothing of its own; the call rang on.
  - A HID key from the TFT (build 51, CBR650R): the write
    `01 ‖ id ‖ 07 ‖ 01 ‖ 07 ‖ 80 ‖ 00` (VOLUME_MUTE as keyboard volume up, the
    shape `AssignmentBuilder` uses for functions 5 and 6) got status 1,
    accepted, and the next long-press down still arrived as a function 7
    notification, with no volume change on the phone. Other usage pages were not
    tried after that. Whether the TFT ignores the event type for this function
    or has no HID link to an iPhone is not known.
  - The official Android app answers with `TelecomManager.acceptRingingCall`
    (`DmPhoneManager`), which has no iOS counterpart. Its GATT table lists the
    HID service, but it lists every standard service, so that says nothing about
    the bike.
  - What works and is not built: `CXCallObserver` (public) reported a ringing
    call, its end and an outgoing call, so the dash could show an "Incoming
    call" popup without a caller name. One ringing Messenger call was not
    reported at all, cause unknown (guess: Messenger was on screen and rang
    inside its own app). iOS's Announce Calls answers by voice through AirPods.
  - What would work with hardware: the rider's Bluetooth settings show "Share
    System Notifications" for the dash entry (which entry was not established).
    That switch governs Apple's notification service for accessories (ANCS),
    through which an accessory, not an app, reads notifications and answers or
    declines calls. The TFT's firmware is not ours; a box between phone and bike
    could use it, and could show callers and messages too.
- **Playlists built, not yet run (2026-12-20).** The rider's shape: menu, then
  music, then the list ("Now playing" and each playlist), then the music page.
  Declined on the way: Playlists as its own main-menu item (build 28), and a
  list without "Now playing" that required a picked playlist (build 30): the
  rider took that back, because an album, a single song, Liked Songs or a
  podcast chosen on the phone could then not be shown on the music page without
  replacing it. Also considered, not built: skipping the list when music plays
  from something that is not a playlist. Unverified on the phone: reading the
  playlists after re-authorizing, the list on the simulator, playing one with
  Spotify running, playing one with Spotify closed (Spotify first resumes what
  it last played, then the playlist replaces it), and that picking the playlist
  already playing does not restart it. Seen on build 32 with Spotify closed: the
  song started twice, Spotify's own resume and then the playlist sent 2.5 s
  later; `SpotifyController.carriesOn` now also runs after the start, untested.
  So that a different playlist than the one Spotify resumes is not heard for
  those seconds, the start is silent: `SystemVolume.silence` turns the volume
  down and `SpotifyController.play` puts it back when the playlist is sent or
  the start fails. Untested, including whether the slider moves from a locked
  phone as it does for volume presses. If the app is ended in those seconds the
  volume stays at zero until the rider turns it up. Unverified at the bike: the
  page on the TFT, and what sets "Now playing" apart from the playlists (the
  rider asked for it to be more distinct): its own header and
  `Icon::ACTIVE_MUSIC`, an icon ID taken from the official app that this app had
  not drawn before. A darker shade for it was tried and declined: the rider
  wants it in the playlists' colours. On build 28 the re-authorization failed
  once with the lost token request (-1005, see the authorization entry), so the
  session never got the playlist scopes and the list stayed empty;
  `SpotifyController.authorize` now holds a background task until the handoff
  answers (`authorizeWait`), untested. With no playlists read the list holds
  only "Now playing" and the dash does not say why; the app's Spotify section
  does. The music page is headed by the playlist the track plays from when it is
  one of the rider's (`SpotifyController.publish`, from the player's context
  URI), else by "Spotify". The name is cut to `headerLength` characters so it
  stays clear of the screen's edges, a length judged on the simulator and not on
  the TFT. After a pick it shows that header over empty lines until Spotify
  reports a track from the picked playlist; reports of the music before are
  dropped meanwhile (`awaited`), since on build 36 a read still under way for an
  earlier press put the old song back for a second. Untested, including
  `contextURI` over the direct link. Liked Songs heads the playlists
  (`SpotifyWebAPI.likedSongs`), played as the context
  `spotify:user:<id>:collection`, which Spotify's documentation does not name
  for the play endpoint. Seen on build 39: it plays, but the player reports
  another context back (a `spotify:playlist:37i9…` URI, the same on every pick
  that session), so the dash waited out its whole read-back before showing the
  track, the header said "Spotify" and a second pick restarted it.
  `SpotifyController.likedContext` now learns the reported context from the
  first pick and `plays` compares against it; after a pick the dash drops only
  reports of the context that played before. Seen working on build 40: Liked
  Songs showed its first track in about a second, the header and the no-restart
  check matched, and the reported context was the same as in the session before.
  That build learnt it from what a closed Spotify resumed, before the pick was
  sent, which was right only because Liked Songs had played last; reports now
  count only once the pick is sent (`awaited.sent`), untested. Left: a
  first-ever pick of Liked Songs while Spotify already plays Liked Songs learns
  nothing and waits out the read-back. Not built: albums and podcasts; a choice
  of which playlists show (declined for now, the rider wants all of them);
  shuffle is left as Spotify has it. A playlist name longer than the screen's
  line is cut off, as track titles are.
- **Main menu unverified at the bike.** Built like the official app's
  (`roadsnitch_features::pages`): music and navigation, up/down move, short
  right opens, MENU goes back (and left on "No route"). Each connection starts
  on the menu, music highlighted (the rider's call, 2026-12-20); switching the
  dash to the app keeps whatever page was up. Assumed, not seen: that long press
  left in the app's mode arrives as MENU (function 8), as the official app's
  tutorial describes. If it does nothing, the log shows what the dash sent. The
  dash does not switch to navigation by itself while a route is active; a popup
  carries the turn on the other pages instead. Mute (function 7) has never
  reached the app from the bike.
- **Navigation screens unverified at the bike.** Built as
  `roadsnitch_features::navigation` (see "Navigation screens" in
  `docs/protocol.md`); the app's demo route ran on the simulator (2026-12-20):
  menu → Navigation, guidance, "End?" all behaved. Our choices: the header names
  the road when known, distances are rounded by our own steps and metric only,
  and "No route" is a menu screen with a back arrow. Not done: timeouts (the
  confirmation could go home on its own), voice for repeat (it only logs), lane
  guidance icons.
- **Saved places: no API found.** Web search found no public API for Google
  Maps' saved or starred places (2026-12-19); Google Takeout exports them as
  GeoJSON, and Google's Data Portability API documents a schema for them,
  whether a third-party app can use it here is unverified. The share sheet from
  Google Maps covers picking a saved place without either.
- **Simulator with the iPhone (2026-12-20).** Works after two fixes in
  `roadsnitch-linux`: it registers the pairing agent (without one BlueZ refused
  iOS's pairing request and dropped the link every few seconds), and the agent
  refuses classic profiles (otherwise iOS routed audio to the laptop). The scan
  list shows the laptop's name. Restarting the simulator keeps the link up but
  replaces its services; build 4 of the app sets up again on
  `didModifyServices`, not yet seen working on the phone (before it, the app had
  to be force-quit). The page now follows the bike's TFT layout from photos.
- **Spotify authorization lost on the first SideStore install.** After moving
  from the cable-installed build to the SideStore one, the app said "Not
  authorized" until Connect Spotify was tapped again. Not investigated: whether
  the token is lost on every update (a Keychain access group tied to the signing
  team would do that) or only on that switch of signer. Related, 2026-12-20,
  after eight reinstalls in a day: the on-screen handoff (`openAndPlay`) showed
  Spotify's authorize screen instead of the quick "X" and stayed in Spotify,
  each time ending in "Authorization failed" (error 1, once `invalid_grant`);
  music still played through the Web API backup. Tapping Agree cleared it on
  2026-12-19. Build 20's log gave the cause: "network connection was lost" on
  the token request to accounts.spotify.com, because `openAndPlay` ended its
  background task once its own play went through, and iOS suspended the app
  while Spotify was still handing back. Build 21 keeps it awake until the
  handoff answers; unverified that the quick "X" is back.
- **Volume uses an undocumented workaround.** `SystemVolume` moves the slider of
  an `MPVolumeView` kept nearly transparent in the window. It worked at the bike
  with the phone locked (2026-12-19), but Apple does not document it, so an iOS
  update can break it; the log then says "no slider in MPVolumeView".
- **Untested: a press App Remote fails is resent through iOS.**
  `SpotifyController.remoteFailed` came from a lost press at the bike (Spotify
  cut the direct link as the press arrived). It relies on App Remote calling
  back with an error when the link drops mid-command; not yet seen happen. A
  skip that went through and still reported failure would skip twice.
- **Declined: switching the dash to the app's screen on connect.** Asking the
  dash to show the app's screen (`0A`) suits events such as a ringing call
  better than every connect. Offered to send it after setup; the rider prefers
  the long press (2026-12-19).
- **Spotify gaps after the bike.** Not tested: a pause of several minutes, and
  previous through iOS. Known gap: right after iOS restarts Spotify, Spotify can
  play for seconds before its servers list it; meanwhile the icon shows paused
  and a pause press does nothing. Seen and harmless: when a press opens a closed
  Spotify, its authorize screen may show (the Connect handoff in `openAndPlay`);
  music starts anyway through the Web API play, so the rider can ignore it.
- **Linux tool fixes untested at the bike.** `scan` now also matches the name
  (`gatt::NAME_PREFIX`), and `Link::connect` scans until the dash is seen; only
  the no-dash path was run (on a desktop). Before the fixes, `info` run beside
  `bluetoothctl scan le` connected (41 characteristics) and then failed reading
  SecurityStatus with ATT `0x0E` while another phone held the key slot.
- **Press sound: unchecked corners.** `PressSound` plays as a system sound, at
  the ringer volume (build 117: loud enough, heard with the phone locked, and
  the music no longer dips, says the user). Not checked: with the phone on
  silent, which may mute system sounds, and inside a helmet at speed.
- **Auto-handoff, still waiting.** Not settled at the bike: no one watched the
  dash through a track ending on its own with the phone locked. Proposed: when
  the app comes on screen, Spotify runs and App Remote is refused, run the
  Connect handoff once by itself (`openAndPlay`'s `initiateSession` without the
  play), so the direct link is up. Presses no longer need it (through iOS they
  reach Spotify in about 10 ms); what it would still give is App Remote's pushed
  player state, so a track that changes on its own reaches the dash at once,
  where the Web API is only read after presses and polled while the app is on
  screen. Decide after the bike: if the dash's title lags behind track changes
  with the phone locked, add it; also check whether App Remote stays connected
  with the phone locked at all. The rider agreed to wait (2026-12-19).
- **A locked press starts a closed Spotify only with Apple Music deleted.** With
  the Apple Music app installed, iOS gives it a command meant for a closed
  Spotify. With it deleted, a toggle through iOS launches Spotify and a second
  one makes it play (`SpotifyController.heardStarting`; simulator, 2026-12-20:
  Spotify swiped away, closed along with this app, and ended by iOS through a
  permission flipped in Settings). Build 27 retries after `startRetryDelay`:
  music 1.3 s after the press, the retry 0.3 s before it (one run). Unverified:
  that a retry never pauses a Spotify that started late; a pause of an hour; all
  of it at the bike. A Spotify swiped away within `runningWindow` still takes
  the "seen running" route, where the first press does nothing and the second
  plays; accepted, a rider does not swipe it away. Decision open: the rider
  keeps Apple Music deleted for now but wants Apple Music support later, and
  with the app installed the toggle goes to it (the dash then says "Open Spotify
  on phone" and background presses only check for Spotify). Tried and failed
  with Apple Music installed: play, pause then play, and two toggles (the second
  started Apple Music); MediaRemote's now-playing override to
  `com.spotify.client` (`MRMediaRemoteSetOverriddenNowPlayingApplication`); a
  play sent to Spotify by name (`MRMediaRemoteSendCommandToApp`); opening
  `spotify:` from the background. Failed with it deleted: a single play; a Web
  API play to the phone's remembered device ID; `LSApplicationWorkspace`'s open
  by bundle ID. Declined by the rider: starting Spotify paused whenever this app
  opens. Untried: a Shortcuts automation that iOS runs (AirPods connecting,
  Driving Focus, or a message sent by a server).
- **Delete the private `roadsnitch-archive` repo.** The project's history before
  open-sourcing (2026-12-20) lives there, private. The rider asked to delete it
  once the public repo was fine, then to leave it for later; deleting needs
  `gh auth refresh -h github.com -s delete_repo` first. The research notes from
  it are kept locally in the gitignored `decompiled/roadsnitch-notes/`.
