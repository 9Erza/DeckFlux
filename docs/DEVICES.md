# Devices

| Device | VID:PID | Status |
|--------|---------|--------|
| AJAZZ AKP05E | `0300:3004` | images and input verified on Windows 11 |
| FHOU 15-key deck (Mirabox 293S clone) | `5548:6670` | key images and side screen seen on Windows 11; presses **not yet confirmed** |

## AJAZZ AKP05E

Verified on firmware `V3.AKP05E.02.014`. The vendor interface has usage page `0xFFA0`,
usage 1, and speaks mirajazz protocol version 3. The protocol constants were first learned
from [LateralHen/opendeck-akp05](https://github.com/LateralHen/opendeck-akp05) (GPL-3.0).

Screens take JPEG rotated 180°. Image indices (mirajazz, from 0):

| Screen | Index | Size |
|--------|-------|------|
| touch strip zones, left to right | 0-3 | 176×112 |
| bottom key row | 5-9 | 120×120 |
| top key row | 10-14 | 120×120 |

112×112 key images leave a dark band at the top and left edges.

| Input | Code | State byte |
|-------|------|-----------|
| keys, top row then bottom row | `0x01`-`0x0A` | 1 down, 0 up |
| knob 1-4 turned | `A0`/`A1`, `50`/`51`, `90`/`91`, `70`/`71` | 0 |
| knob 1-4 pressed (no release event) | `37`, `35`, `33`, `36` | 1 |
| swipe on the strip | `38`, `39` | 0 |
| tap on strip zone 1-4 | `40`-`43` (only `40`, `41` seen) | 0 |

`0xB2` also appears after some strip gestures; its meaning is unknown and it is ignored.

For turns, `x0` is counter-clockwise (left) and `x1` clockwise (right), checked by hand on knob 1.
Checked by hand: `39` is a swipe to the left and `38` a swipe to the right.

The deck expects a keep-alive message about every 10 seconds. When the host stops sending
it, the screens flash white and go dark.

## Mirabox 293S and the FHOU deck

Protocol version 1 of the same family; constants learned from
[4ndv/opendeck-akp153](https://github.com/4ndv/opendeck-akp153) (GPL-3.0). Keys take 85×85 JPEG,
rotated 90° and mirrored both ways. Slots count down each column starting at the right one, and a
key's input code is its slot plus one. A key reports its press only, so it cannot be held: use a
double press. The narrow screen beside the keys is driven as three fields (slots 15 to 17, as on the
original 293S). Images
and the clock on the side screen show on the FHOU (checked by the owner). No keep-alive is
sent.

To check by hand: every key shows its own image upright, each press lights the matching key in
DeckFlux, brightness changes, unplugging and plugging back redraws it.

## Several decks

One deck of each model can be connected at a time. Each keeps its own chosen profile; the window
has a deck selector when more than one is connected.

## Turning the screens off

Brightness 0 leaves the backlight lit (seen on both owned decks). `CRT HAN` turns the screens off
and `CRT DIS` turns them on again; on quit `CRT CLE DC` clears them first. These are what
[DeckBridge](https://github.com/lukasMega/DeckBridge/pull/332) reports for the 293S, with key
input still arriving while asleep. Checked by the owner on both decks for Win+L (off, and back after unlock) and quit (off); that
report itself does not cover the AKP05E.
