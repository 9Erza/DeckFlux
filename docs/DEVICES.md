# Devices

| Device | VID:PID | Status |
|--------|---------|--------|
| AJAZZ AKP05E | `0300:3004` | images and input verified on Windows 11 |
| FHOU 15-key deck | unknown | not identified yet, no driver |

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
Not yet verified by hand: that `39` is a swipe to the left.

The deck expects a keep-alive message about every 10 seconds. When the host stops sending
it, the screens flash white and go dark.
