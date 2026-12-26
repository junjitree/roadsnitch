# 08 — Simulator

A desk stand-in for the TFT, so the iPhone app can be tested without the bike:
`roadsnitch-linux simulator` runs on a Linux machine, the real app connects to
it over Bluetooth exactly as it connects to the bike, and a page in the browser
shows what the dash would draw and sends handlebar presses.

Why now: screens are multiplying (main menu, navigation placeholder, navigation
next), and each layout change otherwise costs a build, an install and a trip to
the bike. The bike side of the link is confirmed (07, field test 2026-12-19), so
the simulator has a known behaviour to copy.

## Pieces

1. **Protocol crate, the dash's half** (`roadsnitch-proto`): the secure-exchange
   reply (a fresh AES key, raw-RSA encrypted to the phone's modulus), the
   validation reply, assignment results, screen receipts, function
   notifications, and decoders for every screen command we encode. Tests run
   each against the phone-side code that already exists, both ways. No Honda
   secret is involved: the simulator makes its own keys.
2. **GATT server** (`roadsnitch-linux simulator`): the dash's services and
   characteristics with the properties the bike showed (AssignmentControl takes
   writes without response; the assignment end gets no result; MODE_HU follows
   it). Advertises the security service under its own name (no "HONDA"), so the
   app lists it first. Keeps its session key in a file; a reset clears it, like
   "Reset Bluetooth pairing".
3. **Browser page**, served by the same command on localhost with the standard
   library only: draws the current screen (header, colours, arrows, icon names,
   text lines), indicators and popup; buttons and keys send presses, including
   the mode switches and the menu press; shows the traffic log.
4. **App: bike and simulator kept apart.** The app remembers one dash today;
   choosing the simulator would replace the bike, and the bike only advertises
   during its pairing window, so switching back could need a pairing reset. The
   app gets a Bike / Simulator switch, each with its own remembered device and
   key, reconnecting by stored ID with no scan.

## Status

Built: pieces 1–4. Checked on a desktop without a phone: BlueZ lists the four
services and the advertisement, the page draws live and menu screens from sample
state, presses without the page header get 403 and a foreign Host 421. Not yet
run with the iPhone: the first desk session is the real test of the GATT server
(characteristic properties, MTU, iOS caching).

Running it: `cargo run -p roadsnitch-linux -- simulator`, open
http://127.0.0.1:8770/, then in the app pick "Simulator" on the Developer page,
scan on the Bike page, and choose the entry marked DASH (iOS likely lists it
under the computer's name, not "simulator").

## Limits, accepted

- The dash's icons are firmware bitmaps we have never seen: the page draws
  labelled placeholders, so it checks layout, colours, text and flow, not the
  look.
- Text fitting is approximate: the dash's font and widths are unknown.
- What the real dash does that we have not seen (refusals, timing, the 128-byte
  padding of its key reply) is not modelled; the bike stays the final test.
- Colours the app never registered draw magenta, to stand out; the bike's
  defaults for them are unknown.
- Long presses follow the official app's tutorial (long left: app, then menu;
  long right: the dash's own screen; long down: mute); not seen at the bike.
