# Dash protocol

How a phone app talks to the CBR650R's TFT dash over Bluetooth LE, as roadsnitch
implements it. Field tests are dated; everything else is what the code in
`crates/roadsnitch-proto` does.

## Transport

Bluetooth LE GATT. The TFT is the GATT server; the phone connects as central.

| Service / characteristic         | UUID                                   |
| -------------------------------- | -------------------------------------- |
| **SecurityService**              | `592c1017-9c7b-4a35-aba6-f268592fb8fc` |
| ↳ ControlPoint                   | `4fa28b27-6938-48f8-980e-7c7c9acc6c1e` |
| ↳ DataSource                     | `ebb3656f-03a5-44ce-a22c-70cfccf5e247` |
| ↳ SecurityStatus                 | `a65b7152-589e-4933-a426-8f729bfad439` |
| **AssignmentService**            | `f0746e98-61d6-4570-be7e-7635c65c21cb` |
| ↳ AssignmentControl              | `4f5fbe6b-474b-4820-833f-95bfbf525d9f` |
| **VehicleInformationService**    | `4d87b1ea-528b-4798-b002-e2e1442a2e86` |
| ↳ CategoryId                     | `3f033888-0211-472e-9405-6525d4e4ddc7` |
| ↳ DestinationId                  | `55f7910b-8cda-458b-9b54-8a7da8cd79d4` |
| ↳ DisplayCapability              | `0ad39e0b-b78d-4252-9917-1aa31a915da7` |
| ↳ SeriesCode                     | `5074e0e8-006f-41ac-aa0f-de6e4649a830` |
| ↳ SwitchType                     | `ddd14e97-636d-4338-a798-94cf7ce13667` |
| ↳ VehicleType                    | `5738696d-45b3-475f-81d8-cc685d56ec18` |
| **DataCommunicationService**     | `8536e103-6771-4d4b-9702-287cb5e1340f` |
| ↳ ControlPoint                   | `d2e23443-f1ad-4293-a70b-a9fd163f7b00` |
| ↳ FunctionNotificationSource     | `6c060578-d1d9-460a-b86f-eb97f01b2227` |
| **DFUService** (firmware update) | `0ea1bd92-5c48-41ad-9b8f-70da1bd08f35` |
| ↳ ControlPoint                   | `13561ecc-f5ed-4109-95c9-2040122b5810` |
| ↳ FirmwareVersion                | `32c7720d-440a-47a8-a866-a8b6bea9eeb6` |
| ↳ Packet                         | `ec2f22ba-a682-42af-b439-68fa72177719` |

`SeriesCode` identifies the model; which code is the CBR650R is not yet known.

DFU is the TFT firmware updater. Out of scope: we never write to it.

## Security handshake

**No static or embedded secret is involved:** the bike generates the session key
and sends it encrypted to a key pair the app makes on the spot.

1. Discover services, then read **SecurityStatus**. A value of `01` means the
   TFT already holds a key for this phone ("already secured"); the app then
   reuses the key it stored earlier instead of exchanging a new one.
2. **Secure exchange** (command `0x02`): the app generates a fresh RSA-1024 key
   pair (exponent 65537) and writes `02 ‖ modulus` to Security ControlPoint, the
   modulus as unsigned big-endian bytes (leading zero byte stripped).
3. The app reads **DataSource**. A one-byte reply is an error. Otherwise it is
   decrypted with raw RSA (no padding) using the private key, giving 128 bytes:
   bytes 0–109 padding, 110–125 the **AES-128 session key**, 126–127 a CRC-16 of
   the key (little-endian).
4. The CRC is CRC-16/ARC (reflected polynomial `0xA001`, initial value 0); the
   app rejects the key if it does not match.
5. **Validation** (command `0x03`): the app AES-128-ECB encrypts (PKCS#7
   padding) the 3 bytes `03 ‖ CRC16(03)`, prefixes a little-endian `u16` value
   `1`, and writes it to Security ControlPoint.
6. It reads DataSource again, drops the first 2 bytes, and decrypts the rest
   with the session key (PKCS#7, falling back to no padding). Status byte `01`
   means success, followed by a little-endian `u32` **increment ID**, which
   looks like a message counter for later traffic (not yet confirmed).

Command `0x04` (key refresh) exists but its use is not known.

**One key slot.** The TFT holds a single session key. When SecurityStatus reads
`01`, the app skips the exchange and reuses the key it stored for that bike. A
second client cannot exchange a new key until the slot is cleared from the dash
menu: General → "Reset Bluetooth pairing". Only one phone can be paired at a
time, so switching between roadsnitch and the official app means a reset each
time.

Pairing window (field test, 2026-12-19): after "Reset Bluetooth pairing" the
dash shows "PROCEEDING", and that is when to connect. A key exchange made then
worked from the iPhone app with no prompt on the dash. Once the screen said
"finished", the dash no longer advertised. Before the reset, with another
phone's key in the slot, reading SecurityStatus failed with ATT error `0x0E`.

Open questions:

- Is BLE bonding (OS-level pairing) also required? Not answered: the app does
  not log whether iOS bonded.

## Link encryption

After the handshake, Data Communication and Assignment traffic is written **in
plaintext** at the application layer. The AES key only proves the pairing (step
5 above). The radio link is most likely encrypted by standard Bluetooth pairing
instead; not confirmed.

## Button assignments (AssignmentService)

The app tells the TFT which handlebar buttons it wants, by writing to
**AssignmentControl**. Every message carries a 16-bit request ID, little-endian,
from a counter that starts at 1.

- **Assign a function** (`01`): `01 ‖ id(u16 LE) ‖ function ‖ event-type …`
  - Event type `02`: the TFT reports presses on FunctionNotificationSource. Used
    for previous, next, back, select, mute, menu and both mode switches.
  - Event type `01`, followed by `07 ‖ usage ‖ 00`: the TFT sends a HID keyboard
    usage instead (usage page `0x07`, usage `0x80` volume up, `0x81` volume
    down). Volume goes straight to the phone as a key press.
- **Register a colour** (`02`): `02 ‖ id(u16 LE) ‖ colour-id ‖ R G B`. The app
  defines the palette itself, so any colours can be registered.
- **End of assignments**: the single byte `03`.

Function IDs:

| ID  | Function  | ID  | Function                     |
| --- | --------- | --- | ---------------------------- |
| 1   | PREVIOUS  | 6   | VOLUME_DOWN                  |
| 2   | NEXT      | 7   | VOLUME_MUTE                  |
| 3   | BACK      | 8   | MENU                         |
| 4   | SELECT    | 9   | MODE_SAB (dash shows app)    |
| 5   | VOLUME_UP | 10  | MODE_HU (dash shows its own) |

## Button presses (FunctionNotificationSource)

A notification whose first byte is the function ID of the button pressed.
`MODE_SAB` and `MODE_HU` report the rider switching the dash between the app's
screens and the bike's own.

## Screens (DataCommunicationService)

The TFT does not take "track info": it renders **generic screen templates**
filled in by the phone. That is what makes the protocol feature-agnostic: music,
calls, messages and navigation all use the same templates.

Commands are written to Data Communication **ControlPoint**; the TFT answers
each with a **receipt** of 3–4 bytes:
`command ‖ request-id ‖ status [‖ error-position]`. Request IDs here are one
byte, wrapping at 255.

Commands:

| Value | Use                                                   |
| ----- | ----------------------------------------------------- |
| `01`  | a full screen: menu or live screen                    |
| `02`  | overlay popup; `02 id 00 00 00` empty (likely clears) |
| `03`  | status indicators in the dash's corner                |
| `0A`  | ask the dash to show the app's screen                 |
| `0B`  | firmware update; out of scope                         |

Which commands a dash accepts comes from VehicleInformation
**DisplayCapability**, a bitmask: `01` indicators, `02` popups, `04` screens.

Common encodings:

- **Text**: a length byte, then UTF-8 bytes, then a colour ID; an empty text is
  the single byte `00` with no colour. Headers and content lines are cut to 30
  UTF-8 bytes, popup text to 90, on code-point boundaries.
- **Icon**: an icon ID; tint and other optional bytes follow only when the icon
  is not `00` (none). Icon IDs are reused per context: the live-screen, menu and
  popup sets overlap numerically.

**Live screen**:
`01 ‖ id ‖ header-bg ‖ header-text ‖ 02 (body type) ‖ body-bg ‖ left action ‖ right action ‖ content-bg ‖ content-icon [‖ tint] ‖ line 1 ‖ line 2`,
where each action is `icon [‖ tint ‖ content-icon ‖ content-tint ‖ bg]`.

**Menu screen**: same header, body type `01`, then up, down, left and right
action icons (each with an optional tint), the content icon, and two text lines.

**Popup**: `02 ‖ id ‖ bg ‖ icon [‖ tint] ‖ text`, then optional left and right
actions (a right action requires a left one).

**Active indicators**: `03 ‖ id ‖ 00 ‖ bitmask`; bits: phone `01`, navigation
`02`, music `04`, message `08`, mute `10`, no network `20`.

A live screen fills the right-hand panel of the TFT, header strip on top, with
small arrows marking the buttons that act; popups run as a bar across the
bottom.

### Music screen

- **Header:** the name of the rider's playlist the track plays from, else the
  player app's name; white on Orange.
- **Body:** Orange.
- **Left action:** live left-arrow glyph tinted black, the retry icon (6) in
  white, on OrangeLight: previous track, for want of an icon of its own. Play
  and pause have no button on the screen.
- **Right action:** live right-arrow glyph tinted black, next icon in white, on
  OrangeLight.
- **Content:** OrangeDark, no content icon; line 1 the track title, line 2 the
  artist, or "Paused" while it is, both white.

Each feature has a colour family: music orange, navigation green, calls purple,
messages blue, weather and volume grey. The icon set also covers calls,
messages, weather, turn-by-turn arrows and lane guidance, so these features can
render on the stock dash without new firmware.

What each press does while the music screen shows:

| Function    | Music page                         |
| ----------- | ---------------------------------- |
| PREVIOUS    | media volume up                    |
| NEXT        | media volume down                  |
| BACK        | previous track (the screen's left) |
| SELECT      | next track (the screen's right)    |
| VOLUME MUTE | play/pause (long press down)       |
| MENU        | up to the list of playlists        |

On the CBR650R (field test, 2026-12-19) the rider's up and down sent PREVIOUS
and NEXT, and left and right sent BACK and SELECT, which then meant play/pause
and next track. No press was seen to trigger the HID volume assignments
(functions 5 and 6). VOLUME MUTE is the long press down in the official app's
tutorial; it has reached the app from the fake dash only, not from the bike.

### Navigation screens

An icon live screen in the navigation colours:

- **Header:** the time left and then the road name ("25 min, Main St"), the time
  first so that a long name loses its end to the line's limit and not the time;
  the road alone, or "Navigating", when nothing is known of either. White on
  Green.
- **Left action:** live left arrow, cancel icon (1), on GreenLight; ends the
  route through a confirmation.
- **Right action:** live right arrow on GreenLight; turns the spoken directions
  off or on, and shows which: the volume-up icon (11) while they are spoken, the
  negative icon (15) while they are not. A press is also said in a popup for a
  moment, "Voice on" or "Voice off" on Green with the volume icon (117) or the
  level-0 one (118). The official app has a repeat here (retry icon, 6), spoken
  by its own synthesizer; neither the icons nor the popup have been seen on the
  TFT.
- **Content:** GreenDark; the manoeuvre's icon in white, line 1 the distance to
  it, or "Arrived" at the destination; no line 2: sent an icon with two lines
  here, the TFT did not draw the screen and kept the one before (build 94), as
  with the menu screen of that shape. Without a "modern display" the icon is the
  active-navigation icon (92) and no distance shows.

Presses: PREVIOUS and NEXT change the volume, BACK asks to end, SELECT turns the
voice off or on, VOLUME MUTE plays or pauses the music as it does on every page
of the app, MENU goes to the main menu. The confirmation is the same kind of
screen headed "End?", content icon cancel (101), left negative (15) back to the
route, right accept (9) to end it.

Without a route the page offers where to go, as menu screens headed "Go to", one
row per screen: each saved shortcut as two lines (its title, "Home", and the
place's name), then "Favorites" and "Recents", each the icon (favourite place
96, search 6) with one line, left out while its list is empty. PREVIOUS and NEXT
move, SELECT starts a route to a shortcut or opens a list, BACK and MENU go to
the main menu. A list is headed by its name and shows one place per screen with
its place among them ("2 of 6"); SELECT starts a route, BACK returns to the
rows. While a route is being found the screen is headed "Finding a route" with
the loading icon (89) and the place's name; if it does not start, two lines say
why. BACK returns from either to the places, and calls off a route still being
found. With nothing to offer the page says "No route".

While a manoeuvre is near and another page shows, a popup carries it: Green, the
manoeuvre's icon in white, the distance and the road as its text, no actions. An
empty popup takes it away.

Manoeuvre content icons (popups use the same numbers): 39 straight, 40 arrive,
41 depart, 42 merge, 43 my location, 44 right, 45 sharp right, 46 slight right,
47 U-turn, 48 fork right, 49 roundabout, 50 ramp right, 51 roundabout exit, 52
arrive on the right, then 53–61 the left-hand counterparts of 44–52 in the same
order, 62–69 roundabout exits 1–8, 70–77 the same mirrored, 78 ferry. Lane
guidance icons are 18–38; 79–85 are a Y junction, construction, rotate, rotate
left, finish flag, flag A and flag B. Which way the unsuffixed and mirrored
roundabout and U-turn icons go has not been looked at.

### Weather screens

What RoadSnitch sends, not the official app's layout: that app shows a live
screen and reads the weather out. Ours is a menu screen in the weather colours
(white on Grey, body GreyLight), silent, one reading per screen:

- **Header:** the route's destination while a route runs, else "Weather".
- **Content:** a weather icon and one line, "Now 31°C Cloudy" or "+3 h 29°C
  Rain". One line, since the TFT does not draw an icon with two.
- **Up and down** step through the readings, with arrows where there is one to
  move to. **Left** and MENU go to the main menu; opening the page again asks
  for the weather again.
- "Fetching weather" with the loading icon (89) while it is asked for, "Weather
  unavailable" with the no-weather icon (91) when it cannot be had.

Weather content icons: 10 sunny, 11 clear (night), 12 sun and cloud, 13 cloudy,
14 rain, 15 storm, 16 snow, 17 fog, 90 forecast (the main menu's weather item).
None of these has been seen on the TFT, and whether its font has the degree sign
is not known.

## Connection sequence

1. Connect; request an ATT MTU of 247.
2. Security: read SecurityStatus; run the secure exchange if the slot is empty,
   else load the saved key; validate.
3. Discover services; read the DFU firmware version, the standard Device
   Information service, and Vehicle Information.
4. Enable notifications on AssignmentControl, then FunctionNotificationSource,
   then Data Communication ControlPoint (receipts).
5. Write the assignments, one at a time, **without response**: the dash refuses
   a write request on AssignmentControl (ATT `0x03`, seen at the bike). Each
   gets an **assignment result** notification on AssignmentControl:
   `command ‖ request-id(u16 LE) ‖ status [‖ error-position]`. Status `01` and
   `0D` count as success; anything else aborts setup. The end-of-assignments
   write gets no result. At the bike the dash then sent MODE_HU on
   FunctionNotificationSource (it is showing its own screen); the rider switches
   to the app's screen with MODE_SAB.
6. Project screens. Before the first screen, send empty active indicators and an
   empty popup, per display capability.

## Not yet known

- Exact receipt status codes, and what the TFT does on an error.
- How the session's increment ID from validation is used, if at all, and key
  refresh (`0x04`).
- Which `SeriesCode` is the CBR650R. Its DisplayCapability read `07`
  (indicators, popups, screens).
- Three further services the dash exposes:
  `CC036C66-E0C9-42CE-B11F-257C546C5AC2`, `146A0176-B46F-48E7-AB74-70A7CE1A5341`
  and `E95A363A-5A67-437A-88A4-153DBE498BF1`.
- The dash advertises as `HONDA BTU <4 hex digits>` without the SecurityService
  UUID in its advertisement, so a scan cannot filter on it.
