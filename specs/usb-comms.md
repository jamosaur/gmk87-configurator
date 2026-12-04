# GMK87 screen interface: USB protocol and Rust implementation outline

Written 2026-12-03. Nothing was sent to a keyboard while writing this file.

## 0. Conventions

- **Byte dumps** are uppercase two-digit hex without prefix, separated by spaces: `04 CB 12`. Bytes are numbered from 0.
- **Numbers, addresses and command codes in prose** carry a `0x` prefix (`0x24`, `0x260000`). Everything else is decimal.
- Multi-byte fields are little-endian unless stated. Pixel data is the exception: big-endian.
- **Status labels** on facts:
  - **[HW]** proven on hardware: sent to a real keyboard by this project's scripts, with the result observed.
  - **[CODE]** read from code (firmware disassembly, vendor tool disassembly, a crate's source) and not exercised here.
  - **[ASSUMED]** a design choice or an inference with no direct evidence.
  - **[VERIFY n]** must be checked before it is relied on. All of these are collected in section 9.2.
- "The keyboard" means the stock firmware. Hardware results come from one keyboard whose device block reports version 0x0112 (section 4.6). Firmware V0104 and V0111 have the same command handlers instruction for instruction in the parts that matter [CODE]; they were never tested.

## 1. Purpose, scope, status

### 1.1 Purpose

This file specifies how a PC program talks to the ZUOYA GMK87 keyboard (USB ID 320F:5055) over its USB **interface 3**, the "screen" interface, and outlines how to implement that in Rust inside this crate (`gmk87_assets` library plus the `gmk87-asset-editor` GUI). With it the editor can:

- read and write the keyboard's settings record (lighting, screen mode, frame counts, clock time);
- read the device information block;
- replace the clock artwork (screen flash blocks 0–3);
- replace the startup animation (blocks 4–37) without losing the user's images;
- upload images to the two image slots (blocks 38–127).

Out of scope: the VIA raw-HID interface (interface 1), firmware update (report ID 5 on interface 2), the 2.4 GHz dongle and Bluetooth (the keyboard answers screen commands only in wired USB mode [CODE]), and custom firmware.

### 1.2 What has been exercised

| Operation | Commands | Status |
|---|---|---|
| Read config record | `0x05` | [HW] Thousands of reads: polled about 3 times a second for several minutes |
| Read device block | `0x03` | [HW] |
| Write config, 48 and 50 bytes at position 0 | `0x01`, `0x06`, `0x02` | [HW] Read-back matched every time. After a 50-byte write with byte 49 = `0B`, the keyboard's VIA interface reported protocol 11 instead of 255 |
| Replace clock artwork | `0x24`, `0x02` | [HW] Three runs; clock visible after a replug |
| Program the startup area without erasing | `0x22` at non-zero positions, `0x02` | [HW] 39,372 packets; whole animation visible after a replug |
| Erase and rewrite the startup animation, slots kept | `0x05`, `0x01`/`0x06`/`0x02`, `0x22` from position 0, `0x02` | [HW] One run with a black/white test pattern; animation played and both image slots were intact after a replug |
| Upload images to the slots | `0x23`, `0x21` | [CODE] only: firmware handlers and the vendor tool's upload routine. Never sent by this project |
| Error reply `FF` in byte 7 for an unknown command | – | [CODE] only. Do not test it (section 6) |
| `0x02` makes the screen run again | `0x02` | Acknowledged in 2 ms [HW]. Its effect on the screen was only ever judged after a replug, so the unfreeze itself is [CODE] [VERIFY 6] |

The firmware verifies nothing it programs, and there is no command that reads the screen flash back. An acknowledged packet proves only that the handler returned. Success is judged on the screen.

### 1.3 What the commands act on

**Screen flash** (8 MB SPI NOR, 128 blocks of 64 KB = 0x10000 bytes) [CODE, block use confirmed against chip dumps]:

| Blocks | Chip addresses | Contents |
|---|---|---|
| 0–3 | 0x000000–0x03FFFF | Clock artwork: 53 images at fixed addresses, last byte used 0x0308C7. This is exactly `Artwork::to_blob()` in this crate |
| 4–37 | 0x040000–0x25FFFF | Startup animation: 34 frames, frame `k` at the start of block `4 + k` |
| 38 … 37+N0 | 0x260000 + i × 0x10000 | Image slot 0: N0 frames (config byte 34) |
| 38+N0 … 37+N0+N1 | 0x260000 + (N0 + i) × 0x10000 | Image slot 1: N1 frames (config byte 46) |
| 38+N0+N1 … 127 | up to 0x7FFFFF | Unused. Never read, never erased by a normal upload |

- A **frame** is 240 × 135 pixels, row by row from the top left, each pixel RGB565 with the **high byte first**: 64,800 bytes. One frame per block, at the block's start. Bytes 64800–65535 of a frame block are never read.
- Slot 1 has no fixed address. It starts where slot 0 ends, so changing N0 moves it. Capacity is 90 frames over both slots.
- Flash can only be programmed from 1 to 0. An erased block reads `FF` (shown as white). Erase works on whole 64 KB blocks only.
- Nothing in the flash is checked by the firmware: no header, count or checksum. Blank clock blocks give a white screen without icons or digits; blank frames are white.

**Config record**: 64 bytes in the main chip's own flash (an append log at 0x83000), with a copy in RAM that the firmware works from. Layout in section 4.4. The keyboard's own lighting and mode keys also save this record, so it changes without the PC.

**Device block**: 64 bytes at the main chip's flash 0x82000, describing the device. Layout in section 4.6. Read-only over USB.

**Two RAM flags** (lost on reboot) [CODE]:

- *Freeze flag*: set by `0x22` at position 0, `0x24` at position 0, and `0x23`. While set the screen is not updated. Cleared by `0x02`, or by a reboot. A replug reboots the firmware when the keyboard is in wired mode (the startup animation played after each replug [HW]) [VERIFY 6].
- *Slot-erase flag*: set by `0x23` until its erase has finished.

## 2. Transport

### 2.1 The device and its interfaces

USB 2.0 full speed, vendor 0x320F, product 0x5055, `bcdDevice` = firmware version (0x0104, 0x0111, 0x0112). Strings: manufacturer "RDR", product "ZUOYA GMK87". Four HID interfaces [CODE: descriptors in the firmware image; the interface 3 descriptor bytes were also read from sysfs on the development machine, HW]:

| Interface | Use | Usage page / usage | Endpoints |
|---|---|---|---|
| 0 | Boot keyboard | 0x0001 / 0x06 | EP1 IN |
| 1 | Raw HID (VIA) | 0xFF60 / 0x61 | EP4 IN 32 bytes, EP6 OUT 32 bytes |
| 2 | N-key rollover, media keys, mouse, firmware update | several | EP2 IN |
| **3** | **Screen protocol** | **0xFF1C / 0x92** | **EP5 OUT interrupt, 64 bytes, 1 ms; EP3 IN interrupt, 8 bytes, 1 ms** |

Interface 3 report descriptor (37 bytes):

```
06 1C FF 09 92 A1 01 85 04 19 00 2A FF 00 15 00
26 FF 00 75 08 95 3F 91 00 19 00 2A FF 00 75 08
95 07 81 00 C0
```

That is: one application collection, **report ID 4**, a 63-byte output report and a 7-byte input report. With the ID byte in front, the host sends 64 bytes and receives 8.

The keyboard must be in wired USB mode. In its other connection modes the screen handler does not run [CODE]; a program then sees no reply at all.

### 2.2 Finding the interface

Never identify the interface by its position in a list or by a device node number. On the development machine the four interfaces were `hidraw0`, `hidraw2`, `hidraw3` and `hidraw4` (the screen); the numbers change between boots and machines.

**Linux, sysfs** (the check all working scripts use) [HW]. For each `/sys/class/hidraw/hidrawN`:

1. `device/uevent` contains the line `HID_ID=0003:0000320F:00005055`.
2. `device/report_descriptor` starts with `06 1C FF` and contains `85 04`.

Reading these files does not open the device node.

**hidapi (all platforms)**: enumerate vendor 0x320F / product 0x5055 and keep the entry with `usage_page == 0xFF1C` (and `usage == 0x92`). Use `interface_number == 3` as a second check where the backend reports it. What the `hidapi` crate (2.6.7) does per platform, read from its source and not run [VERIFY 2]:

| Platform / backend | `usage_page` | `interface_number` |
|---|---|---|
| Linux, hidraw backends | parsed from the sysfs report descriptor | from the USB `bInterfaceNumber` attribute |
| Linux, libusb backends | **not available** (the accessor is compiled out) | available |
| Windows (`windows-native` backend) | from the HID capabilities | parsed from the `MI_xx` part of the hardware ID; reported as 0 when absent |
| macOS | from IOKit | from the IOKit USB interface number; −1 when absent |

If more than one keyboard matches, do not guess: make the user pick, or refuse.

Windows and macOS have never been tried with this keyboard [VERIFY 3]. Points to check there: that the vendor-page interface opens without a special driver or permission (macOS may ask for Input Monitoring because the device is a keyboard), and the framing in 2.3.

### 2.3 Report framing

| | Linux hidraw [HW] | `hidapi` (documented contract) |
|---|---|---|
| Write | One `write()` of exactly 64 bytes. Byte 0 is the report ID `04`, then the 63 report bytes. It returns 64 | `write(&buf)` with the same 64 bytes: "the first byte of data must contain the Report ID" [CODE: crate docs] |
| Read | One `read()` returns 8 bytes. Byte 0 is the report ID `04` | "The first byte will contain the Report number if the device uses numbered reports", so 8 bytes with `04` first [CODE: crate docs] |

On Linux the crate's `linux-native` backend does the same `write()`, `poll()` and `read()` on the hidraw node as the working scripts [CODE]. For Windows and macOS the framing is the documented contract only [VERIFY 1].

The protocol layer is specified against the Linux hidraw form: **64 bytes out with `04` first, 8 bytes in with `04` first**. A backend that delivers anything else must convert it inside the transport. The reference scripts read into a 64-byte buffer and accept any reply of at least 8 bytes, using the first 8.

Always send the full 64 bytes. With the fast receive path that command `0x01` enables, the firmware processes its previous buffer again if a packet arrives with length 0 or above 64 [CODE].

### 2.4 Permissions

Linux needs read/write access to the hidraw node. The rule in use on the development machine, `/etc/udev/rules.d/50-gmk87.rules` [HW]:

```
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="320f", ATTRS{idProduct}=="5055", MODE="0666"
SUBSYSTEM=="usb", ATTRS{idVendor}=="320f", ATTRS{idProduct}=="5055", MODE="0666"
```

It opens all four interfaces to every local user, including the ones that carry keystrokes. A narrower variant for distribution, not tried [VERIFY 4]:

```
# /etc/udev/rules.d/70-gmk87.rules  (must sort before 73-seat-late.rules for uaccess to apply)
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="320f", ATTRS{idProduct}=="5055", ENV{GMK87_KEYBOARD}="1"
ENV{GMK87_KEYBOARD}=="1", ATTRS{bInterfaceNumber}=="03", TAG+="uaccess"
```

(Two rules because all `ATTRS` in one rule must match on the same parent device, and the IDs and the interface number sit on different parents.) Apply with `udevadm control --reload` and a replug.

### 2.5 Exchange discipline

1. **One request, one reply.** Write one report, then read until its reply arrives or the timeout expires. Never write while a reply is outstanding. The firmware handles one packet per main-loop pass and replies after the flash operation has finished [CODE]; this discipline is what every working run used [HW].
2. **No sequence numbers and no retries.** Order is carried only by the position field. Nothing in the protocol detects a lost or repeated packet, and repeating a position-0 packet erases again.
3. **Drain before each operation.** After opening, read with a short timeout until a read times out, and discard what arrived [HW: scripts use 50 ms and 200 ms]. This removes replies left over from an earlier, aborted exchange. Treat more than a handful of stale reports as an error.
4. **A reply is checked, not searched for.** The first report read after a write must be the reply (section 3.3). Anything else stops the operation. (The vendor tool reads once more when the command byte differs [CODE]; with rule 3 that is not needed.)
5. **While waiting, do nothing to the device.** During the erase started by `0x22` or `0x24` at position 0 the keyboard runs no main loop: it scans no keys and answers no USB control requests [CODE]. Do not close, reopen or reset the device, and warn the user not to unplug.
6. **One program at a time.** hidraw does not give exclusive access. Another tool writing to interface 3 at the same time would interleave packets. Keep a single thread in a single process responsible for the device.

### 2.6 Timeouts and pacing

Measured on hardware: about 2 ms per packet round trip (slowest seen 4 ms); 0.34–0.35 s per erased 64 KB block (1.370, 1.383 and 1.397 s for 4 blocks; 11.686 s for 34 blocks).

| Wait | Value to use | Basis |
|---|---|---|
| Drain | read with 50 ms timeout until one times out | scripts [HW] |
| Reply to `0x01`, `0x02`, `0x03`, `0x05`, `0x06`, `0x21`, and `0x22`/`0x24` at a non-zero position | 5 s | script value [HW]; real replies take 2–4 ms |
| Reply to `0x24` at position 0 (erases 4 blocks) | 120 s | measured about 1.4 s [HW]; scripts used 60 s |
| Reply to `0x22` at position 0 (erases 34 blocks when the counts are 0) | 120 s | measured 11.686 s [HW]; script used 600 s |
| Reply to `0x23` (erases N0 + N1 blocks, at most 90) | 120 s | vendor tool's read timeout [CODE]; expected about 0.34 s per block, 31 s for 90 [VERIFY 8] |
| Pause between the `0x06` reply and the following `0x02` | 100 ms | scripts [HW] |
| Pause after a config write sequence, before the read-back | 200 ms | scripts [HW] |
| Pause after the last data packet, before `0x02` | 100 ms | startup script [HW]; the clock runs sent `0x02` with no pause and it was acknowledged [HW]; the vendor tool uses 10 ms [CODE] |
| Pause after the first `0x21` packet | 500 ms | vendor tool [CODE] |

Whether the pauses around the config write and after the first `0x21` are required is not known; they are what the working runs and the vendor tool used [VERIFY 7]. A generous erase timeout costs nothing: on a timeout the program only stops, it never resends. Write timeout: the vendor tool allows 1 s [CODE]; a failed or short write stops the operation.

Expected durations: clock artwork about 9 s (3,552 packets); startup animation about 95 s (12 s erase, 39,372 data packets, two config writes); slot upload about 2.4 s per frame plus the erase, roughly 4 minutes for 90 frames [estimate].

## 3. Packet format

### 3.1 Request: 64 bytes, host to keyboard

| Byte | Field | Notes |
|---|---|---|
| 0 | Report ID | Always `04`. The firmware ignores packets that start with anything else [CODE] |
| 1–2 | Checksum | u16, little-endian: the sum of bytes 3 to 63 |
| 3 | Command | One of the nine in section 4. Nothing else may ever be sent |
| 4 | Length | Number of payload bytes, 0–56 |
| 5–7 | Position | 24-bit, little-endian, in bytes. Meaning depends on the command |
| 8–63 | Payload | `Length` bytes of data, then zeros |

- The checksum cannot overflow: 61 bytes of at most 255 sum to at most 15,555.
- The firmware never reads the checksum (bytes 1–2 are only copied into the reply) [CODE, all three versions]. Send it anyway, as every known host tool does. The consequence: **a damaged packet is not rejected**. Nothing in the protocol protects the data.
- The firmware does not limit the length byte. A value above 56 would program memory that follows the packet buffer [CODE]. The host must enforce 56.

Checksum:

```
sum = 0
for i in 3..=63: sum += packet[i]
packet[1] = sum & 0xFF
packet[2] = sum >> 8
```

### 3.2 Reply: 8 bytes, keyboard to host

One reply per processed request, sent when the command has finished.

| Byte | Normal reply | Reply to read commands `0x03` and `0x05` |
|---|---|---|
| 0 | `04` | `04` |
| 1–2 | checksum, copied from the request | same |
| 3 | command, copied | same |
| 4 | length, copied | data byte 0 |
| 5–7 | position, copied | data bytes 1–3 |

Exceptions [CODE]:

- A command byte without a handler: the reply is the request's first 8 bytes with **byte 7 = `FF`**.
- `0x23`: the reply is sent only when its erase has finished. Requests sent in between are executed but get no reply.
- The vendor tool also treats `FE` in byte 7 as an error. The firmware analysis describes no path that produces `FE` [VERIFY 10].

### 3.3 Checking a reply

Let `req` be the request's first 8 bytes and `rep` the report read.

1. Fewer than 8 bytes, or `rep[0..4] != req[0..4]` → unexpected reply. Stop.
2. For `0x03` and `0x05`: the data is `rep[4..8]`. Done.
3. For every other command: `rep[0..8] == req[0..8]` → acknowledged.
4. Otherwise, if `rep[4..7] == req[4..7]` and `rep[7]` is `FF` or `FE` → the keyboard rejected the command. Stop.
5. Otherwise → unexpected reply. Stop.

Rule 4 cannot misfire on valid traffic: no operation in this file uses a position at or above 0xFE0000, so a correct echo never has `FF` or `FE` in byte 7.

### 3.4 Worked example

The first packet of a clock artwork upload, as sent to the keyboard on 2026-12-03 [HW]: command `0x24`, length 56 = `38`, position 0, payload = the first 56 bytes of the default clock artwork (`assets/default-clock.bin`).

```
04 CB 12 24 38 00 00 00 00 00 00 00 00 F0 00 87
03 B2 03 B2 03 B2 03 B2 03 B2 03 B2 03 B2 03 B2
03 B2 03 B2 03 B2 03 B2 03 B2 03 B2 03 B2 03 B2
03 B2 03 B2 03 B2 03 B2 03 B2 03 B2 03 B2 03 B2
```

Checksum: 0x24 + 0x38 + (0xF0 + 0x87) + 24 × (0x03 + 0xB2) = 36 + 56 + 375 + 4344 = 4811 = 0x12CB, sent as `CB 12`.

Reply, 1.397 s later (after the erase of blocks 0–3): `04 CB 12 24 38 00 00 00`.

The shortest packet, command `0x02` with no payload [HW]: request `04 02 00 02 00 00 00 00` followed by 56 zero bytes; reply `04 02 00 02 00 00 00 00` after 2 ms.

## 4. Commands

Every example below marks its origin: *captured* (the header bytes were recorded during a hardware run), *reconstructed* (built with the reference packet function from data recorded in a hardware run: the scripts log assembled records, not single packets), or *constructed* (never sent). All checksums were recomputed for this file.

### 4.1 Summary

| Cmd | Name here | Position | Payload | Effect | Status |
|---|---|---|---|---|---|
| `0x01` | Start | 0 | none | Turns on the firmware's fast receive path. Optional | [HW] |
| `0x02` | Finish | 0 | none | Turns it off; clears the freeze flag | [HW] acknowledged |
| `0x03` | Read device block | 0, 4, … 60 | 4 zero bytes | Returns 4 bytes | [HW] |
| `0x05` | Read config record | 0, 4, … 60 | 4 zero bytes | Returns 4 bytes | [HW] |
| `0x06` | Write config | 0 | 50 record bytes | Appends a new record; settings and clock take effect | [HW] |
| `0x21` | Slot data | offset from 0x260000 | 1–56 bytes | Programs; no erase | [CODE] |
| `0x22` | Startup data | offset from 0x040000 | 1–56 bytes | Position 0 **erases** first, then programs | [HW] |
| `0x23` | Erase slots | 0 | none | Erases the slot blocks; reply when done | [CODE] |
| `0x24` | Clock data | absolute, below 0x040000 | 1–56 bytes | Position 0 **erases blocks 0–3** first, then programs | [HW] |
| any other | – | – | – | Reply with `FF` in byte 7. **Never send** | [CODE] |

The same nine commands, with the same addresses and bounds, exist in V0104, V0111 and V0112 [CODE].

### 4.2 `0x01` Start

| | Bytes |
|---|---|
| Request | `04 01 00 01 00 00 00 00`, then 56 × `00` |
| Reply | `04 01 00 01 00 00 00 00`, at once |

Sets a flag that makes the main loop read the endpoint directly. The flag clears itself after 200 ms without a packet, and no other command tests it, so `0x01` is not required for anything [CODE]. It is sent before `0x06` because every working config write did so [HW], and before `0x21` because the vendor tool does [CODE]. The clock and startup runs sent their `0x24` and `0x22` packets without it [HW].

Example (constructed; this exact packet was sent in every config write [HW]): as in the table.

### 4.3 `0x02` Finish

| | Bytes |
|---|---|
| Request | `04 02 00 02 00 00 00 00`, then 56 × `00` |
| Reply | `04 02 00 02 00 00 00 00`, at once (2 ms measured) |

Clears the fast-receive flag and the freeze flag [CODE]. It does not touch the slot-erase flag. Every flash session must end with it, or the screen stays as it was until a replug. Harmless when no session is open.

Example: captured, section 3.4.

### 4.4 `0x05` Read config record

| | Byte | Value |
|---|---|---|
| Request | 3 | `05` |
| | 4 | `04` |
| | 5–7 | position `p`: 0, 4, 8, … 60 |
| | 8–11 | `00 00 00 00` |
| Reply | 0–3 | request bytes 0–3 |
| | 4–7 | record bytes `p` … `p+3` |

Reads from the stored record (the flash log), not from RAM [CODE]. Changes nothing. Sixteen reads return the whole record. No `0x01`, `0x02` or other preparation is needed [HW].

Details outside what the scripts use [CODE] [VERIFY 11]: the firmware copies `length` bytes into the packet buffer and returns buffer bytes 8–11, so a length below 4 returns the request's own payload bytes in the remaining places; a position above 63 reads nothing and returns the request's payload bytes 0–3; a position of 61–63 with length 4 reads past the record. Use only length 4 with positions 0 to 60 in steps of 4.

Example exchanges, reconstructed from the record read on 2026-12-03 18:59 (`logs/config-tail-fix-2026-12-03.log`):

```
position  0   request 04 09 00 05 04 00 00 00 …   reply 04 09 00 05 00 11 08 00
position 32   request 04 29 00 05 04 20 00 00 …   reply 04 29 00 05 06 00 49 10
position 48   request 04 39 00 05 04 30 00 00 …   reply 04 39 00 05 00 0B FF FF
position 60   request 04 45 00 05 04 3C 00 00 …   reply 04 45 00 05 FF FF FF FF
```

#### The config record (64 bytes)

The same offsets hold in the payload of `0x06`. Status column: **seen** = the byte was watched changing on the keyboard while the matching key was pressed, or was written and read back [HW]; **code** = from the firmware or the vendor's files [CODE]; **tool** = taken from a third-party tool, unconfirmed; **unknown**.

| Byte | Meaning | Values | Status |
|---|---|---|---|
| 0 | Record check byte. If a written record has 2 or more here, the firmware discards it and saves its previous settings again. A change between 0 and 1 restarts the backlight effect. What 0 and 1 stand for is not known | `00` or `01` | code |
| 1 | Backlight effect | 0 off, 1 wave, 2 colour cloud, 3 vortex, 4 mix colour, 5 breathe, 6 light, 7 slowly off, 8 stone, 9 laser, 10 starry, 11 flowers open, 12 traverse, 13 wave bar, 14 meteor, 15 rain, 16 scan, 17 trigger colour, 18 centre spread | seen (0, 2, 3, 4, 10); range and names from the firmware and the vendor's VIA file (code) |
| 2 | Backlight brightness | 0 (dark) – 9 (full) | seen |
| 3 | Backlight speed | 0 (fastest) – 4 (slowest) | seen |
| 4 | Backlight direction flag, used by effects 1, 2, 3, 4, 5, 12 and 18. No key writes it | zero / not zero; which way each means is not known (a third-party tool says 0 left to right, 1 right to left) | code |
| 5 | Backlight colour mode | `FF` rainbow, `00` single colour from bytes 6–8 | seen |
| 6–8 | Backlight colour: red, green, blue | e.g. `FF 00 68` pink | seen |
| 9 | Position on the keyboard's 46-step colour wheel | 0–45. The keyboard's colour key sets it and recalculates bytes 6–8 | seen |
| 10–17 | Not used by the firmware: stored and loaded, never read | `00` | code |
| 18 | Colour choice used by effect 17 only | 0–3 | code |
| 19 | Swaps WASD with the arrow keys. Nothing in the firmware writes it | `00` normal, anything else swapped | code |
| 20 | N-key rollover | `FF` on, `00` off; `FF` on the keyboard read | code |
| 21 | Windows-key lock (also blocks the Menu key) | `00` off; the keyboard's key writes `FF` | code |
| 22 | Not used by the firmware | `00` | code |
| 23 | Not used by V0111 and V0112. In V0104 this byte does what byte 48 does later | `00` | code |
| 24–25 | Not used by the firmware | `00` | code |
| 26 | Read only: the LED indicator colour key is ignored when this is 1. Purpose not known | `00` | code |
| 27 | Windows/Mac layout flag. Follows the slide switch and survives a factory reset | `FF` while the switch is closed, else `00` | code |
| 28 | LED indicator mode | 0 breathing, 1 rainbow, 2 slow breathing, 3 fixed colour, 6 off | seen |
| 29 | LED indicator brightness level. No reachable key changes it, so only a config write does | 0–9 | code (one third-party tool calls it saturation) |
| 30 | Not used by the firmware | `02` | code |
| 31 | LED indicator rainbow | `FF` on, `00` off | seen |
| 32 | LED indicator colour | 0 red, 1 orange, 2 yellow, 3 green, 4 teal, 5 blue, 6 purple, 7 white | seen (0, 6, 7); the rest from the firmware's palette table (code) |
| **33** | **What the screen shows** | **0 clock, 1 image slot 0, 2 image slot 1** | code |
| **34** | **Slot 0 frame count (N0)** | 0–90 | seen |
| **35** | **Clock: second** | BCD, `00`–`59` | seen |
| **36** | **Clock: minute** | BCD | seen |
| **37** | **Clock: hour** | BCD, 24-hour, `00`–`23` | seen |
| **38** | **Clock: day of week** | 0 = Sunday … 6 = Saturday | seen |
| **39** | **Clock: day of month** | BCD, `01`–`31` | seen |
| **40** | **Clock: month** | BCD, `01`–`12` | seen |
| **41** | **Clock: year − 2000** | BCD, `00`–`99` | seen |
| 42 | "Set the clock at power-up" flag, checked once when the keyboard starts | `01` in the factory default record, `00` on the keyboard read; a factory reset writes 0 | code |
| **43–44** | **Milliseconds per frame for the image slots**, u16 little-endian | 100 by default (`64 00`) | code |
| 45 | Backlight switch | 0 on, 1 off | seen |
| **46** | **Slot 1 frame count (N1)** | 0–90 | seen |
| 47 | 255 − backlight saturation | `00` full saturation; the keys change it in steps of 15 | code |
| **48** | **Key scan mode** (V0111, V0112) | `00` normal, `FF` the alternate fast mode | code; written and read back [HW] |
| **49** | **VIA protocol version the keyboard reports** (V0111, V0112) | `0B` = 11 (default), `09` = 9 | [HW]: after writing `0B` the VIA interface answered 11 |
| 50–63 | Not used by the firmware. `00` in the factory default record; `FF` after any host write, which never covers them | | code [VERIFY 12] |

Rows marked "not used" and the meanings of bytes 0, 4, 19, 20, 26, 27, 29 and 42 come from a later cross-check of every read and write of the record in the V0112 code (`firmware/docs/stock-config-bytes.md`, section "Code cross-reference"). "Not used" means that search found no access other than whole-record copies. Three consequences for an implementation:

- **Byte 0 must be written as 0 or 1.** Send it back as it was read. With 2 or more the keyboard silently drops the whole record, and the read-back shows the old settings.
- **The record can lag behind the keyboard.** The saturation, effect, colour and backlight-toggle keys only mark the record for saving; it is written when Fn is released. Brightness and speed save on their own key release. A read while Fn is held returns the older values [CODE].
- **A factory reset on the keyboard** keeps bytes 27, 33–41, 43, 44, 46 and 49, writes 0 to bytes 42, 45 and 47, and returns everything else to the factory values, including byte 48 [CODE].

BCD means two decimal digits, one per nibble: 59 is `59`. The date 2026-12-03 18:59:10, a Thursday, is bytes 35–41 = `10 59 18 04 03 12 26`.

Factory default record, bytes 0–49, identical in all three firmware versions except byte 49 (`00` in V0104) [CODE]:

```
00 01 09 02 00 FF FF FF FF 00 00 00 00 00 00 00
00 00 00 00 FF 00 00 00 00 00 00 00 00 09 02 FF
00 00 49 00 00 09 00 04 12 23 01 64 00 00 11 00
00 0B
```

So the factory state is clock mode, 73 + 17 frames (which fills blocks 38–127 exactly) and 100 ms per frame.

The record as read from the keyboard on 2026-12-03 18:59:10, after the 50-byte write of section 4.5 [HW]:

```
00 11 08 00 00 00 FF 00 68 2A 00 00 00 00 00 00
00 00 02 00 FF 00 00 00 00 00 00 00 01 09 02 00
06 00 49 10 59 18 04 03 12 26 00 64 00 01 11 1E
00 0B FF FF FF FF FF FF FF FF FF FF FF FF FF FF
```

### 4.5 `0x06` Write config

| | Byte | Value |
|---|---|---|
| Request | 3 | `06` |
| | 4 | `32` (50) |
| | 5–7 | `00 00 00` |
| | 8–57 | record bytes 0–49 |
| | 58–63 | `00` |
| Reply | 0–7 | request bytes 0–7, after the write |

What the keyboard does [CODE]:

1. Position 0 starts a **new 64-byte record**: the log offset advances by 64, and when the sector is full (60 records) the sector is erased and the log starts again.
2. It programs `length` bytes at `record + position`. **Bytes of the new record that the packet does not cover stay `FF`.** The firmware uses the packet's length; the "48 bytes" of older tools is only their convention.
3. On the next main-loop pass the RAM copy is reloaded from the new record and compared with the old one:
   - byte 1 changed → the lighting effect restarts;
   - byte 33 changed, or equal to 1 → the display is reset (everything redrawn);
   - byte 35, 36 or 37 differs → **the keyboard's clock is set from bytes 35–41**;
   - byte 48 changed → a routine runs and the key buffers are cleared (byte 48 is the key scan mode).

Rules that follow:

- **Always send 50 bytes.** A 48-byte write leaves bytes 48 and 49 at `FF`: the keyboard then reports VIA protocol 255 and runs the alternate key scan mode. This happened to the development keyboard and was repaired with a 50-byte write [HW]. Take bytes 48 and 49 from the record just read, never from a constant. That is also right for V0104, where they are plain zeros.
- **Always put the current local time in bytes 35–41.** Writing a stored time back would set the clock to the past. (If hour, minute and second all equal the keyboard's RAM copy the clock is not set at all [CODE]; with the current time that needs a one-in-86,400 coincidence. Not handled.)
- **Always write a whole record at position 0.** A non-zero position programs into the existing record, which can only clear bits. Positions above 63 are acknowledged and ignored. Neither is used.
- Do not write in a loop or on every slider movement: each write appends a record and every 60th write erases a flash sector. Write once per user action [ASSUMED: ordinary flash endurance].
- Bytes 34 and 46 describe what is in the screen flash. Change them only as part of the operations in sections 5.5 and 5.6.
- A two-packet write that also sets bytes 50–63 (position 0 with 56 bytes, then position 56 with 8) follows from the code but was never tried. Do not use it [VERIFY 12].

Example, reconstructed from `logs/config-tail-fix-2026-12-03.log`: the 50-byte write that set bytes 48–49 to `00 0B` at 18:59:10 [HW].

```
04 9D 04 06 32 00 00 00 00 11 08 00 00 00 FF 00
68 2A 00 00 00 00 00 00 00 00 02 00 FF 00 00 00
00 00 00 00 01 09 02 00 06 00 49 10 59 18 04 03
12 26 00 64 00 01 11 1E 00 0B 00 00 00 00 00 00
```

Reply: `04 9D 04 06 32 00 00 00`. The read-back is the second record dump in section 4.4.

### 4.6 `0x03` Read device block

Request and reply are exactly as for `0x05` with command byte `03`; the data comes from the device block. Same position and length rules.

Example exchanges, reconstructed from `logs/lighting-test-2026-12-03-b.log` [HW]:

```
position  0   request 04 07 00 03 04 00 00 00 …   reply 04 07 00 03 AA 55 00 00
position 20   request 04 1B 00 03 04 14 00 00 …   reply 04 1B 00 03 00 0F 32 55
position 28   request 04 23 00 03 04 1C 00 00 …   reply 04 23 00 03 12 01 00 F0
position 32   request 04 27 00 03 04 20 00 00 …   reply 04 27 00 03 87 02 22 5A
```

#### The device block (64 bytes)

As read from the keyboard [HW]:

```
AA 55 00 00 03 00 18 00 02 00 00 00 00 00 00 00
00 00 00 00 00 0F 32 55 50 00 01 00 12 01 00 F0
87 02 22 5A 00 00 00 00 00 00 00 00 00 00 00 00
00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```

| Byte | Value | Meaning | Status |
|---|---|---|---|
| 0–1 | `AA 55` | Signature. If it is missing at boot the firmware erases all settings and writes its defaults | code |
| 2–3 | `00 00` | Unknown | unknown |
| 4 | `03` | Unknown | unknown |
| 5 | `00` | Unknown | unknown |
| 6 | `18` | Unknown. 24 is the payload size the vendor tool uses in its second connection mode | guess |
| 7 | `00` | Unknown | unknown |
| 8 | `02` | Unknown | unknown |
| 9–20 | `00` | Unknown | unknown |
| 21–22 | `0F 32` | USB vendor ID, little-endian (0x320F) | code: same in all three images |
| 23–24 | `55 50` | USB product ID, little-endian (0x5055) | code |
| 25–27 | `00 01 00` | Unknown | unknown |
| 28–29 | `12 01` | Firmware version, little-endian (0x0112). `04 01` and `11 01` in the other images | code |
| 30 | `00` | Unknown | unknown |
| 31 | `F0` | Screen width, 240 | inferred from the value |
| 32 | `87` | Screen height, 135 | inferred |
| 33 | `02` | Unknown | unknown |
| 34 | `22` | 34, the number of startup frames | inferred; the firmware does not read it |
| 35 | `5A` | 90, the number of slot blocks | inferred; the firmware does not read it |
| 36–63 | `00` | Unknown | unknown |

Apart from the signature in bytes 0–1, the firmware never reads this block: its RAM copy has no reader, and the screen code and the USB descriptor use their own built-in numbers (later code cross-check, same source as above). The rows marked unknown are therefore values for the host only, and their meaning is not known. The three firmware images differ only in byte 28.

The block is written from the firmware's built-in default when the settings are first set up or reset, so bytes 28–29 name the firmware that last did that, usually the running one [ASSUMED]. The USB descriptor's `bcdDevice` is the direct source for the running version.

### 4.7 `0x24` Clock data

| | Byte | Value |
|---|---|---|
| Request | 3 | `24` |
| | 4 | length, 1–56 |
| | 5–7 | position = **absolute chip address**, 0 … 0x03FFFF |
| | 8… | data |
| Reply | 0–7 | request bytes 0–7, after erase and programming |

What the keyboard does:

- **Position 0**: waits for the screen bus to be idle, **erases blocks 0, 1, 2, 3** one after the other without returning to the main loop, sets the freeze flag, then programs the payload at address 0. The reply arrives after all of it: 1.370–1.397 s measured [HW].
- **Position 1 … 0x03FFFF**: programs the payload at that address. No erase, no flag change. Reply after about 2 ms [HW].
- **Position 0x040000 and above**: nothing is programmed; the packet is still acknowledged [CODE].

Consequences:

- Every packet with position 0 erases again. Send it exactly once per upload, first, and never resend it.
- Only the start address is bounded. A packet that starts below 0x040000 and runs past it programs into block 4, the first startup frame [HW: used deliberately, with a 2-byte packet at 0x03FFFF, to write the single byte at 0x040000]. The host must keep `position + length <= 0x040000`.
- Packets at non-zero positions do not set the freeze flag and do not wait for the screen bus. Outside a frozen session they can collide with the screen's own flash reads [CODE]. Always begin with the position-0 packet.
- Length 0 sends an empty program command to the chip [CODE]. Do not send it.
- The keyboard is unresponsive during the erase (section 2.5).

Example: captured, section 3.4. The packets that follow it in the same upload (reconstructed; this data was sent in three runs [HW]):

```
position 0x000038   04 60 14 24 38 38 00 00, then 28 × (03 B2)       reply 04 60 14 24 38 38 00 00
position 0x030890   04 53 2F 24 38 90 08 03, then the last 56 bytes   reply 04 53 2F 24 38 90 08 03
```

### 4.8 `0x22` Startup animation data

| | Byte | Value |
|---|---|---|
| Request | 3 | `22` |
| | 4 | length, 1–56 |
| | 5–7 | position = **offset from chip address 0x040000**. Frame `k` (0–33) starts at `k × 0x10000` |
| | 8… | data |
| Reply | 0–7 | request bytes 0–7, after erase and programming |

What the keyboard does:

- **Position 0**: waits for the screen bus, then **erases blocks 4, 5, 6, … up to and including block 37 + N0 + N1**, where N0 and N1 are bytes 34 and 46 of the config copy in RAM. The loop does not return to the main loop and has no cap or timeout. Then it sets the freeze flag and programs the payload at 0x040000.
- **Any position**: programs at `0x040000 + position` if that is below `(38 + N0 + N1) × 0x10000`. Otherwise nothing is programmed and the packet is still acknowledged.

**This is the dangerous command.** With the factory counts (73 + 17) a position-0 packet erases blocks 4–127: the startup animation and every user image. Only with **both counts at 0** does it erase exactly blocks 4–37. Proven [HW]: with the counts written as 0 and read back as 0, the reply came after 11.686 s (34 blocks × 0.344 s; 124 blocks would take about 43 s), and both image slots were intact afterwards. Section 5.5 is the only permitted way to send this packet.

With both counts at 0 the program bound is 0x260000, so positions at or above 0x220000 are ignored: the command cannot write into the slot area in that state [CODE].

The other consequences listed for `0x24` apply here too: one position-0 packet per upload and never resent; non-zero positions neither erase nor freeze; no zero-length packets; the keyboard is unresponsive for the whole erase, about 12 seconds.

Examples. The erase packet of the proven run, reconstructed (test pattern, frame 0 all zeros) [HW]:

```
request  04 5A 00 22 38 00 00 00, then 56 × 00
reply    04 5A 00 22 38 00 00 00     after 11.686 s
```

Later packets of the same run (reconstructed):

```
frame 0, offset 56          04 92 00 22 38 38 00 00, then 56 × 00
frame 0, last 8 bytes       04 3F 01 22 08 18 FD 00, then 8 × 00       (position 64792 = 0x00FD18)
frame 2, offset 0           04 5C 00 22 38 00 00 02, then 56 × 00      (position 0x020000)
```

### 4.9 `0x23` Erase slot blocks

Never sent by this project. Everything here is [CODE] [VERIFY 8].

| | Bytes |
|---|---|
| Request | `04 23 00 23 00 00 00 00`, then 56 × `00` |
| Reply | `04 23 00 23 00 00 00 00`, **only when the erase has finished** |

What the keyboard does:

- If the freeze flag and the slot-erase flag are both clear: it sets both, waits for the screen bus, and then erases **blocks 38 … 37 + n**, `n = min((N0 + N1) mod 256, 90)`, one block per main-loop pass. The main loop keeps running, so the keys keep working. When the last block is done it clears the slot-erase flag and sends the reply. The freeze flag stays set.
- **If either flag is already set, it erases nothing.** With only the freeze flag set the reply comes at once. Data sent afterwards with `0x21` is then programmed over the old images and both are ruined. A session that was not closed with `0x02` leaves the freeze flag set, so always send `0x02` before `0x23` (the config write that precedes it ends with one).
- Requests sent while the erase runs are executed but not acknowledged. Send nothing until the reply arrives.

The counts come from the config in RAM, which is why the config with the new counts must be written first. The erase never covers less than both slots.

Expected reply time: about 0.34 s per block, so up to about 31 s for 90 blocks [estimate from the measured rate of the other erase path]. The vendor tool waits up to 120 s.

### 4.10 `0x21` Image slot data

Never sent by this project. [CODE] [VERIFY 8].

| | Byte | Value |
|---|---|---|
| Request | 3 | `21` |
| | 4 | length, 1–56 |
| | 5–7 | position = **offset from chip address 0x260000** |
| | 8… | data |
| Reply | 0–7 | request bytes 0–7, after programming |

Programs at `0x260000 + position` when that is below 0x800000; otherwise nothing is programmed and the packet is still acknowledged. It never erases, tests no flag and does not look at the config. The host places the data:

- slot 0, frame `i`: position `i × 0x10000`;
- slot 1, frame `j`: position `(N0 + j) × 0x10000`.

Position 0 has no special meaning here. Erasing is the job of `0x23`.

Examples (constructed, never sent; a frame of pure red, pixel value 0xF800):

```
slot 0 frame 0, offset 0      04 79 1B 21 38 00 00 00, then 28 × (F8 00)
slot 0 frame 1, offset 0      04 7A 1B 21 38 00 00 01, then 28 × (F8 00)      (position 0x010000)
any frame's last 8 bytes      04 1E 05 21 08 18 FD 00, then 4 × (F8 00)       (frame 0: position 0x00FD18)
```

### 4.11 Command bytes that must not be sent

Every byte other than the nine above gets the `FF` reply and does nothing, in the three firmware versions analysed [CODE]. That is no licence to try them: an earlier probe that scanned a range of command bytes with position 0 is the likely cause of a keyboard losing its clock artwork and part of its startup animation, because `0x22` and `0x24` were in the range. The vendor tool contains builders for further command bytes (`0x07`, `0x09`, `0x0B`, `0x12`, `0x15`, `0x17`, `0x1A`, `0x1B`, `0x1C`, `0xAA`), presumably for other products; on this keyboard they are unhandled.

## 5. Operations

### 5.0 Common rules

- `exchange(packet, timeout)` means: write the 64 bytes, read one report within `timeout`, check it as in section 3.3. A missing, unexpected or rejecting reply **ends the operation at once: nothing further is sent**, not even `0x02`. Section 5.8 says what state that leaves.
- Every operation starts with: find the interface (2.2), open it, drain (2.5).
- Timeouts and pauses are those of section 2.6.
- "Now" is the PC's local time, taken at the moment the packet is built.
- Cancelling is allowed only between packets of a data phase. A cancelled operation still performs its closing steps (`0x02`, config restore).
- Data is sent in chunks of 56 bytes; the last chunk of a frame or blob is shorter. A chunk that is entirely `FF` may be skipped after an erase, because erased flash already reads `FF` [HW: the startup run did this].

### 5.1 Read the config record [HW]

1. For `p` = 0, 4, … 60: `exchange(0x05, position p, payload 00 00 00 00)`; append reply bytes 4–7.
2. The 64 bytes are the record. If bytes 0–47 are all `FF` the record is blank: report it and refuse every write.

Sixteen packets, about 35 ms.

### 5.2 Write the config record [HW]

Input: a change to apply (possibly none, for a plain time sync).

1. Read the record (5.1) → `current`. Stop if blank.
2. Build the 50-byte payload: bytes 0–47 = `current` with the change applied; bytes 35–41 = now; bytes 48–49 = `current[48..50]`.
3. Refuse if byte 33 selects a slot whose frame count is 0, or if the change touches bytes 34, 46, 48 or 49 (those have their own operations).
4. Save `current` as a backup file (format in 5.7). If saving fails, stop.
5. `exchange(0x01)`.
6. `exchange(0x06, position 0, payload)`.
7. Pause 100 ms. `exchange(0x02)`.
8. Pause 200 ms. Read the record again (5.1) → `back`.
9. Check `back[0..35] == payload[0..35]` and `back[42..50] == payload[42..50]`. The time bytes 35–41 are not compared. Bytes 50–63 are expected to read `FF` (a 50-byte write leaves them erased, so a factory record's zeros there are gone after the first host write by any tool). A mismatch is reported; nothing is retried.

35 packets. *Repairing bytes 48–49* (a keyboard left at `FF FF` by an older tool) is the same sequence with bytes 48–49 = `00 0B` instead of the current values. Offer it only as an explicit action, and only when the device block reports V0111 or V0112.

### 5.3 Read the device block [HW]

As 5.1 with command `0x03`. Check that bytes 0–1 are `AA 55`.

### 5.4 Replace the clock artwork [HW]

Input: the clock blob, 0x040000 bytes, from `Artwork::to_blob()`. Only its first 0x0308C8 bytes (198,856, exactly 3,551 chunks of 56) are sent. The rest is zero padding that the firmware never reads; it is left erased, as in the working runs.

1. The user has confirmed that blocks 0–3 will be erased.
2. Preflight: read the config record (5.1). This changes nothing and proves that the keyboard answers before anything is erased.
3. `exchange(0x24, position 0, blob[0..56])` with the 120 s timeout. **Blocks 0–3 are now erased and the screen is frozen.** Reply after about 1.4 s.
4. For `p` = 56, 112, … 0x030890: `exchange(0x24, position p, blob[p..p+56])`. 3,550 packets, about 7 s. Report progress. On cancel go to step 5.
5. Pause 100 ms. `exchange(0x02)`.
6. Tell the user to unplug and replug the keyboard. The clock redraws an element only when its value changes or after a display reset, so the new artwork appears completely only after a restart [CODE; the replug is what the working runs did, HW] [VERIFY 9].

No config write is involved and the clock time is not touched.

### 5.5 Replace the startup animation [HW]

Input: 34 frames of 64,800 bytes each.

1. The user has confirmed that blocks 4–37 will be erased, and has been told the keyboard will not react for about 12 seconds.
2. Read the config record (5.1) → `orig`. Stop if blank.
3. Save `orig` as a backup file, and record that a restore is pending (5.7). If saving fails, stop.
4. If `orig[34] != 0` or `orig[46] != 0`: write a config (5.2 steps 5–7) whose bytes 0–47 are `orig` with **byte 34 = 0 and byte 46 = 0** and the time set to now, and whose bytes 48–49 are `orig[48..50]`. Pause 200 ms.
5. Read the config record again → `chk`. **Proceed only if** `chk[34] == 0` and `chk[46] == 0` and `chk[0..35]`, `chk[42..48]` equal what step 4 sent (or `orig`, if step 4 was skipped) and `chk[48..50] == orig[48..50]`. Otherwise stop: nothing has been erased; restore the config (5.7).
6. `exchange(0x22, position 0, frame0[0..56])` with the 120 s timeout. **Blocks 4–37 are now erased and the screen is frozen.** Reply after about 11.7 s. Record the reply time: well above 20 s means more than 34 blocks were erased, which must be reported as probable loss of the slot images.
7. For each frame `k` = 0 … 33 and each offset `o` = 0, 56, … 64792: `exchange(0x22, position k × 0x10000 + o, chunk)`, skipping the chunk already sent in step 6. The last chunk of every frame is 8 bytes. 39,371 packets if none is skipped, about 80 s. On cancel go to step 8.
8. Pause 100 ms. `exchange(0x02)`.
9. If step 4 wrote a config: write `orig[0..48]` with the time set to now, plus `orig[48..50]` (5.2 steps 5–7). Pause 200 ms, read back, compare as in 5.2 step 9.
10. Clear the pending-restore record. Tell the user to replug to see the animation.

The read-back in step 5 reads the stored record; the erase uses the RAM copy, which the firmware reloads from that record on its next main-loop pass, long before the next packet [CODE]. The measured erase time confirms it [HW].

The proven run: 19,741 packets in 51.9 s, every one acknowledged (16 + 3 + 16 + 1 + 19,685 + 1 + 3 + 16; the white frames of the test pattern were skipped).

### 5.6 Upload images to both slots [CODE, untested] [VERIFY 8]

This is the vendor tool's sequence with read-backs added. It has **not** been run by this project. The first hardware run needs the user's explicit approval and a keyboard whose images are expendable.

Input: `slot0` (N0 frames), `slot1` (N1 frames), the display mode to select (0, 1 or 2), the frame interval in ms. Both slots are always sent together: the erase covers both, and slot 1's position depends on N0.

Checks before anything is sent: `N0 + N1 <= 90` (and at least 1, except when clearing both slots, see the end of this section); every frame is 64,800 bytes; mode 1 needs N0 ≥ 1, mode 2 needs N1 ≥ 1.

1. The user has confirmed that all images in both slots will be replaced.
2. Read the config record → `orig`. Stop if blank. Save a backup file.
3. Write the config (5.2 steps 5–7): `orig` with byte 33 = mode, byte 34 = N0, byte 46 = N1, bytes 43–44 = interval, time = now, bytes 48–49 from `orig`. The `0x02` that ends this sequence also guarantees the freeze flag is clear.
4. Pause 200 ms. Read back; stop unless bytes 34 and 46 hold N0 and N1.
5. `exchange(0x23)` with the 120 s timeout. **Blocks 38 … 37 + N0 + N1 are now erased and the screen is frozen.** Send nothing while waiting. Record the reply time. (Once the real rate is known, a reply that comes much too early should stop the upload: it means nothing was erased. Until then only report it.)
6. `exchange(0x01)`.
7. Data with `0x21`, in this order: slot 0 frame 0 … N0−1, then slot 1 frame 0 … N1−1. Frame number `f` in that combined order goes to positions `f × 0x10000 + o`, `o` = 0, 56, … 64792. After the very first packet (position 0) pause 500 ms. On cancel go to step 8.
8. Pause 100 ms. `exchange(0x02)`.

Difference from the vendor tool: it pads every frame to 65,536 bytes and sends the padding (uninitialised memory). The firmware never reads those 736 bytes, so they are not sent here; the startup run left the same bytes unsent in blocks 4–37 [HW].

Clearing both slots needs no flash command: steps 1–4 alone, with N0 = N1 = 0 and mode 0. The old frames stay in the flash, unused.

**What not to copy:** `gmk87_screen.py` in the project root. It sets one count only, sends `0x23` (which erases both slots) and rewrites block 38 alone, so it wipes the other slot; its slot 1 upload goes to block 38 although the firmware reads slot 1 from block 38 + N0; it writes 48-byte configs and puts the stored time back instead of the current time.

### 5.6.1 Replace slot 0 alone, keeping slot 1 [CODE, untested] [VERIFY 8]

Added 2026-12-03. Not the vendor tool's sequence: it is derived from section 4.9 (the `0x23` erase covers blocks 38 … 37 + N0 + N1 as counted in RAM) and uses the count trick that 5.5 proved for the other erase. It has **not** been run on hardware, and it rests on `0x23` and `0x21`, which have not either. Same approval rule as 5.6.

It is possible only when the new slot 0 has **exactly as many frames as the keyboard counts in slot 0**: slot 1 starts where slot 0 ends, so any other length would move it. Slot 1 alone can never be replaced: every erase that reaches it starts at block 38 and takes slot 0 first.

Input: `frames` (N0 of them), the display mode, the frame interval.

1. The user has confirmed that slot 0 will be replaced.
2. Read the config record → `orig`. Stop if blank. Stop unless byte 34 equals the number of frames given, and N0 + N1 ≤ 90. Mode 2 needs N1 ≥ 1. Save a backup file and mark it as a pending restore.
3. Write the config: `orig` with **byte 46 = 0**, the interval, and the mode (clock instead of slot 1 while slot 1 is counted out), time = now, bytes 48–49 from `orig`.
4. Pause 200 ms. Read back; stop unless the record is what was written (byte 34 = N0, byte 46 = 0).
5. `exchange(0x23)` with the 120 s timeout. With the counts as written, **blocks 38 … 37 + N0 are erased** and slot 1 is not reached. Record the reply time.
6. `exchange(0x01)`.
7. Data with `0x21`: frame `f` at positions `f × 0x10000 + o`. Nothing at or past `N0 × 0x10000`. 500 ms after the first packet. On cancel go to step 8.
8. Pause 100 ms. `exchange(0x02)`.
9. Write the config again with byte 46 = N1 and the requested mode; read back. Remove the pending-restore mark. (Skipped when step 3 already wrote exactly this, that is with N1 = 0.)

Giving a slot up needs no flash command: a config write with its count at 0 (slot 0 only together with slot 1, for the same reason as above). The frames stay in the flash.

### 5.7 Config backup and restore [HW]

Backup file, the format the scripts already write (so backups are interchangeable):

```json
{ "record_hex": "<128 hex digits: the 64 bytes as read>", "read_at": "2026-12-03 18:59:10" }
```

File name `config-backup-YYYYMMDD-HHMMSS.json`; never overwrite an existing file. A *pending restore* is a second small file naming the backup that must be written back; it exists from 5.5 step 3 until step 10 and survives a crash of the program. On start, if one exists, offer the restore.

Restore: read the record → `now` and save it as a backup of its own. Write (5.2 steps 5–9) bytes 0–47 from the backup with the time set to the current time, and bytes 48–49 from `now` (as the keyboard has them, not from the file). Restoring frame counts is right only while the slot blocks still hold what those counts describe; that is the case after a failed startup operation.

### 5.8 Stopping halfway: states and recovery

General rules: after a missing or unexpected reply the program sends nothing more. The user waits until any erase must have finished (2 minutes is ample), replugs the keyboard, and the program starts again with a harmless read (5.1). A replug clears the freeze flag; it does not change the config record or the flash.

| Operation, stopped at | State of the keyboard | Recovery |
|---|---|---|
| Any read (5.1, 5.3) | Unchanged | Replug, try again |
| Config write: `0x01` not answered | Unchanged | Replug, read, try again |
| Config write: `0x06` not answered | The new record may or may not exist | Replug, read, compare with the backup, write again if needed |
| Config write: `0x02` not answered | New record written. The fast-receive flag clears itself after 200 ms | Read to confirm |
| Clock: `0x24` position 0 not answered | Blocks 0–3 erased in part or in full; screen frozen. Clock mode shows a white or partly drawn screen | Wait, replug, run 5.4 again from the start |
| Clock: a data packet not answered, or cancelled | Blocks 0–3 erased and partly written. Frozen unless `0x02` was sent (it is, on cancel) | Replug if frozen, run 5.4 again |
| Clock: final `0x02` not answered | Artwork complete; screen frozen | Replug |
| Startup: step 5 check fails | Nothing erased. Config may hold zero counts | Restore config (5.7) |
| Startup: `0x22` position 0 not answered | Blocks from 4 upward erased in part or in full; screen frozen; **config has both counts at 0**, so the image slots cannot be shown although their data is intact | Wait, replug, restore config (5.7), then run 5.5 again |
| Startup: a data packet not answered | Blocks 4–37 erased and partly written (missing parts are white); frozen; counts 0 | Replug, restore config, run 5.5 again |
| Startup: cancelled | Partly written; `0x02` sent and config restored by the operation | Run 5.5 again when ready |
| Startup: final config write fails | Animation complete; counts 0 | Restore config (5.7) |
| Slots: config written, `0x23` not sent | New counts, old images: the slots show old frames in the wrong split | Restore config, or run 5.6 again |
| Slots: `0x23` not answered | Slot blocks erased in part or in full; slot-erase and freeze flags may be set | Wait, replug, run 5.6 again |
| Slots: a data packet not answered, or cancelled | Erased and partly written; counts already new | Replug if frozen, run 5.6 again |
| Slot 0 alone (5.6.1): stopped between steps 3 and 9 | **Config counts slot 1 as empty**, so it cannot be shown although its data is intact; slot 0 erased or partly written from step 5 on; frozen from step 5 until `0x02` | Wait, replug, restore config (5.7), then run 5.6.1 again |
| Slot 0 alone: cancelled | Slot 0 partly written; `0x02` sent and slot 1's count written back by the operation | Run 5.6.1 again when ready |
| Program or PC dies | As the row for the step it was in. The pending-restore file tells the next start to offer 5.7 | – |
| Cable pulled or power lost during an erase | A block can be left half erased (seen on a spare keyboard's chip) | Run the operation again; its erase cleans the block |

Rerunning an operation from the start is safe: its erase step runs again. For the startup operation restore the config first, as the table says; otherwise the rerun would read the zero counts as the original and "restore" zeros at its end. What is never safe is resending a single position-0 packet inside a running operation.

## 6. Safety rules for an implementation

1. **Nine command bytes exist.** The code must be unable to put any other value in byte 3. No "send raw packet" function, no command scan, no probing.
2. **`0x22` at position 0 is sent from one place only**, and that place first reads the config record and refuses unless bytes 34 and 46 are both 0 in that read.
3. **Position-0 packets of `0x22` and `0x24` are sent once per operation and never resent.**
4. **Stop on the first missing, unexpected or rejecting reply.** Send nothing afterwards, not even `0x02`. Never retry a packet. Never reopen the device and continue.
5. **Back up the config record to disk before every config write**, and refuse to write when the record reads as blank.
6. **Every config write carries 50 bytes, the current time, and bytes 48–49 as read.** Byte 0 is sent as read and must be 0 or 1; refuse to write a record that has anything else there.
7. **Confirm with the user before every erase** (5.4, 5.5, 5.6, 5.6.1), naming what will be erased and how long the keyboard will be unresponsive.
8. **Enforce the bounds the firmware does not:** payload at most 56 bytes and at least 1 for data commands; `0x24`: `position + length <= 0x040000`; `0x22`: `position + length <= 0x220000`; `0x21`: `position + length <= (N0 + N1) × 0x10000`; read positions 0–60 in steps of 4.
9. **One exchange at a time, from one thread.** Do not close the device, start another operation or let the program exit while an operation runs; closing the window must wait for the operation or cancel it cleanly.
10. **Never claim the data was verified.** The result message says the packets were acknowledged and asks the user to look at the screen.
11. **Only the wired keyboard, VID 320F PID 5055, usage page 0xFF1C.** Refuse when several match and none was chosen.
12. **The untested operations (5.6 and 5.6.1) stay behind an explicit "untested" confirmation** until they have been run successfully.

## 7. Rust implementation outline

The crate today: library `gmk87_assets` (edition 2024; modules `artwork`, `compose`, `edit`, `layers`, `pngio`, `project`, `rgb565`, `text`), documented in `lib.rs` as the GUI-independent core, and a GUI binary (`main.rs`, `app.rs`, `ui.rs`) on the pinned Rune toolkit. Errors are `Result<T, String>` throughout. Pixels are `u16` RGB565 in memory and serialised with `to_be_bytes()`. `artwork::SCREEN_W`/`SCREEN_H` are 240/135. The GUI already has tabs `Home`, `Lighting`, `Clock`, `Startup`, `TimeSync`, `Images` (`app::Section`); all but `Clock` are placeholders.

### 7.1 Module layout

```
src/usb/
  mod.rs        constants, re-exports
  packet.rs     Command, Packet, checksum, check_reply
  record.rs     ConfigRecord, ClockTime, DeviceBlock, backup JSON
  frame.rs      Frame: one 240 x 135 screen image and its 64,800-byte form
  transport.rs  Transport trait; HidapiTransport and device discovery (behind a cargo feature)
  link.rs       Link<T>: the only code that performs exchanges; one typed method per packet kind
  ops.rs        the operations of section 5, progress and cancellation
  worker.rs     background thread, Job and Event channels
  mock.rs       MockKeyboard: a Transport that behaves like the firmware
```

Add `pub mod usb;` to `lib.rs`. Nothing under `usb/` depends on Rune. Put the HID dependency behind a feature (for example `hid`, on by default) so `cargo test --lib --no-default-features` runs every protocol test with no HID library present.

### 7.2 Choice of HID access

| Option | For | Against |
|---|---|---|
| **`hidapi` crate** | One API on Linux, Windows and macOS. Enumeration gives usage page and interface number. `read_timeout` built in. `HidDevice` is `Send`. On Linux its hidraw backends do exactly what the proven scripts do | The default Linux feature compiles bundled C and needs libudev's development files. Report-ID handling on Windows and macOS is documented, not tested here |
| `nusb` (pure Rust USB) | No C code | Wrong layer. Interface 3 is a HID interface owned by the operating system's HID driver. On Linux the kernel driver would have to be detached from the interface; on Windows a generic driver would have to be installed for it; on macOS the system HID driver holds it. It also needs access to the USB device node instead of the hidraw node [general platform knowledge, not tested] |
| Direct hidraw (`std::fs::File` plus `poll`) | Exactly the proven path; needs only `libc` (already in `Cargo.lock` through other crates) | Linux only; discovery through sysfs must be written by hand |
| `async-hid`, `hidraw` crates | – | An async runtime for a strictly sequential protocol; or Linux only with a 0.0.x version |

**Recommendation: `hidapi`, behind the `Transport` trait.** The trait keeps the choice reversible: a direct hidraw transport is about 60 lines if the dependency turns out to be unwelcome on Linux.

What was and was not confirmed about versions:

- Looked up with `cargo search` and the crates.io API on 2026-12-03: `hidapi` 2.6.7 (published 2026-08-27, MIT), `nusb` 0.2.9, `async-hid` 0.5.3, `hidraw` 0.0.7. Check again before adding one.
- `hidapi` 2.6.7 features, from its crates.io metadata and `build.rs`: default is `linux-static-hidraw` (bundled C, and the build script calls `pkg_config::probe_library("libudev")`); also `linux-static-libusb`, `linux-shared-hidraw`, `linux-shared-libusb`, `linux-native` (Rust code on hidraw, through the `udev` crate, which uses the system's libudev), `linux-native-basic-udev` (the same Rust code through the `basic-udev` crate), `windows-native`, `macos-shared-device`.
- **On the development machine libudev's development files are not installed** (`pkg-config libudev` fails, no `libudev.h`), so the default feature will not build there as it is. Either install them or use `default-features = false, features = ["linux-native-basic-udev"]`, which by its build script needs neither C nor libudev. Not built or run for this file [VERIFY 5].
- Do not use a libusb backend: it does not report the usage page (section 2.2) and takes the interface away from the kernel's HID driver.
- API used below, read from the 2.6.7 source: `HidApi::new()`, `HidApi::device_list()`, `DeviceInfo::{vendor_id, product_id, usage_page, usage, interface_number, release_number, path, open_device}`, `HidDevice::{write(&[u8]) -> HidResult<usize>, read_timeout(&mut [u8], i32 ms) -> HidResult<usize>}` (0 bytes means timeout).

A source of local time is also needed (bytes 35–41). `std` has none. Keep it out of `usb/`: the operations take a `now` function. The GUI supplies it from one small dependency of the implementer's choice (`jiff`, `chrono` and `time` are the usual candidates; none is in this crate's `Cargo.lock` today).

### 7.3 Constants

```rust
pub const VENDOR_ID: u16 = 0x320F;
pub const PRODUCT_ID: u16 = 0x5055;
pub const INTERFACE: i32 = 3;
pub const USAGE_PAGE: u16 = 0xFF1C;
pub const USAGE: u16 = 0x92;
pub const REPORT_ID: u8 = 0x04;
pub const REQUEST_LEN: usize = 64;
pub const REPLY_LEN: usize = 8;
pub const MAX_PAYLOAD: usize = 56;
pub const RECORD_LEN: usize = 64;
pub const CONFIG_WRITE_LEN: usize = 50;
pub const BLOCK: u32 = 0x1_0000;
pub const FRAME_BYTES: usize = 64_800;          // SCREEN_W * SCREEN_H * 2
pub const STARTUP_FRAMES: usize = 34;
pub const SLOT_CAPACITY: usize = 90;
pub const CLOCK_SEND_LEN: usize = crate::artwork::IMAGES_END; // 0x0308C8
```

### 7.4 Packets

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Command {
    Start = 0x01,
    Finish = 0x02,
    ReadDevice = 0x03,
    ReadConfig = 0x05,
    WriteConfig = 0x06,
    SlotData = 0x21,
    StartupData = 0x22,
    EraseSlots = 0x23,
    ClockData = 0x24,
}

impl Command {
    /// For decoding only (the mock, log output). Nothing builds a `Packet` from a raw byte.
    pub fn from_byte(b: u8) -> Option<Command> { /* match on the nine values */ }

    /// Reply bytes 4-7 carry data instead of echoing the request.
    pub fn is_read(self) -> bool {
        matches!(self, Command::ReadDevice | Command::ReadConfig)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Packet([u8; REQUEST_LEN]);

impl Packet {
    /// Private to `usb`: only `Link`'s typed methods build packets.
    pub(super) fn new(cmd: Command, pos: u32, payload: &[u8]) -> Result<Packet, UsbError> {
        if payload.len() > MAX_PAYLOAD {
            return Err(UsbError::Invalid(format!("payload of {} bytes", payload.len())));
        }
        if pos > 0x00FF_FFFF {
            return Err(UsbError::Invalid(format!("position {pos:#x}")));
        }
        let mut p = [0u8; REQUEST_LEN];
        p[0] = REPORT_ID;
        p[3] = cmd as u8;
        p[4] = payload.len() as u8;
        p[5..8].copy_from_slice(&pos.to_le_bytes()[..3]);
        p[8..8 + payload.len()].copy_from_slice(payload);
        let sum = checksum(&p);
        p[1..3].copy_from_slice(&sum.to_le_bytes());
        Ok(Packet(p))
    }

    pub fn bytes(&self) -> &[u8; REQUEST_LEN] { &self.0 }
    pub fn header(&self) -> [u8; REPLY_LEN] { self.0[..REPLY_LEN].try_into().unwrap() }
    pub fn position(&self) -> u32 { u32::from_le_bytes([self.0[5], self.0[6], self.0[7], 0]) }
}

/// Sum of bytes 3..=63. At most 61 * 255 = 15,555, so it cannot wrap.
pub fn checksum(p: &[u8; REQUEST_LEN]) -> u16 {
    p[3..].iter().map(|&b| u16::from(b)).sum()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// The request's first 8 bytes came back.
    Echo,
    /// Bytes 4-7 of the reply to a read command.
    Data([u8; 4]),
}

/// Section 3.3.
pub fn check_reply(sent: &Packet, cmd: Command, got: &[u8]) -> Result<Reply, UsbError> {
    let want = sent.header();
    let bad = || UsbError::BadReply { sent: want, got: got.to_vec() };
    if got.len() < REPLY_LEN || got[..4] != want[..4] {
        return Err(bad());
    }
    if cmd.is_read() {
        return Ok(Reply::Data(got[4..8].try_into().unwrap()));
    }
    if got[..8] == want {
        return Ok(Reply::Echo);
    }
    if got[4..7] == want[4..7] && matches!(got[7], 0xFE | 0xFF) {
        return Err(UsbError::Rejected { sent: want, status: got[7] });
    }
    Err(bad())
}
```

### 7.5 Errors

The crate has no error-derive dependency (`thiserror` appears in `Cargo.lock` only through other crates), and its functions return `String` errors. Use a plain enum with a hand-written `Display`, so the GUI can show `err.to_string()` as it does today and still match on the variant:

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsbError {
    /// No interface with VID 320F, PID 5055 and usage page FF1C.
    NotFound,
    /// More than one keyboard and none chosen.
    Ambiguous(usize),
    /// Opening, writing or reading failed at the operating-system level.
    Io(String),
    /// No reply within the timeout. Nothing further was sent.
    NoReply { sent: [u8; 8], waited: std::time::Duration },
    /// A reply that is not the expected one.
    BadReply { sent: [u8; 8], got: Vec<u8> },
    /// Byte 7 of the reply was FF (no such command) or FE.
    Rejected { sent: [u8; 8], status: u8 },
    /// The link already failed once; it refuses to send again.
    Stopped,
    /// Wrong input: frame size, frame count, position, payload length.
    Invalid(String),
    /// The config record reads as all FF.
    BlankConfig,
    /// A read-back did not show what was written.
    Mismatch { what: &'static str, expected: Vec<u8>, got: Vec<u8> },
    /// The backup file could not be written; nothing was sent to the keyboard after that.
    Backup(String),
}

impl std::fmt::Display for UsbError { /* one plain sentence per variant */ }
impl std::error::Error for UsbError {}

/// Where an operation stopped. `Display` gives the recovery text of section 5.8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage { Preflight, ReadConfig, Backup, WriteConfig, VerifyConfig, Erase, Data, Finish, RestoreConfig }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region { Clock, Startup, Slots }

/// What a failed operation left behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub error: UsbError,
    pub stage: Stage,
    /// The freeze flag is probably set: the screen stays as it is until a replug.
    pub screen_frozen: bool,
    /// The record on the keyboard may differ from `backup` (counts zeroed, or new counts).
    pub config_changed: bool,
    /// A region was erased and is not completely rewritten.
    pub incomplete: Option<Region>,
    pub backup: Option<ConfigRecord>,
    pub packets_acknowledged: u64,
}
```

### 7.6 Records

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfigRecord(pub [u8; RECORD_LEN]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayMode { Clock = 0, Slot0 = 1, Slot1 = 2 }

/// Local time as the keyboard stores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockTime {
    pub year: u8,    // 0-99, years since 2000
    pub month: u8,   // 1-12
    pub day: u8,     // 1-31
    pub weekday: u8, // 0 = Sunday
    pub hour: u8,    // 0-23
    pub minute: u8,
    pub second: u8,
}

fn bcd(v: u8) -> u8 { (v / 10) << 4 | (v % 10) }
fn from_bcd(b: u8) -> Option<u8> { (b >> 4 < 10 && b & 15 < 10).then(|| (b >> 4) * 10 + (b & 15)) }

impl ClockTime {
    /// Bytes 35..=41 of the record.
    pub fn to_bytes(self) -> [u8; 7] {
        [bcd(self.second), bcd(self.minute), bcd(self.hour), self.weekday,
         bcd(self.day), bcd(self.month), bcd(self.year)]
    }
}

impl ConfigRecord {
    pub fn is_blank(&self) -> bool { self.0[..48].iter().all(|&b| b == 0xFF) }

    pub fn display_mode(&self) -> Option<DisplayMode> { /* byte 33 */ }
    pub fn slot_frames(&self) -> (u8, u8) { (self.0[34], self.0[46]) }
    pub fn frame_interval_ms(&self) -> u16 { u16::from_le_bytes([self.0[43], self.0[44]]) }
    pub fn time(&self) -> Option<ClockTime> { /* bytes 35..=41, None if not BCD */ }
    pub fn scan_mode(&self) -> u8 { self.0[48] }
    pub fn via_protocol(&self) -> u8 { self.0[49] }
    // Lighting: backlight_effect (1), brightness (2), speed (3), colour mode (5), rgb (6..=8),
    // wheel position (9), backlight_off (45), saturation (255 - byte 47),
    // indicator mode (28), level (29), rainbow (31), colour (32). Getter and setter each.

    pub fn set_time(&mut self, t: ClockTime) { self.0[35..42].copy_from_slice(&t.to_bytes()); }

    /// The 50 bytes a config write sends: this record's bytes 0-47 with `now`, then `tail`.
    pub fn write_payload(&self, now: ClockTime, tail: [u8; 2]) -> [u8; CONFIG_WRITE_LEN] {
        let mut out = [0u8; CONFIG_WRITE_LEN];
        out[..48].copy_from_slice(&self.0[..48]);
        out[35..42].copy_from_slice(&now.to_bytes());
        out[48..].copy_from_slice(&tail);
        out
    }

    /// Equal apart from the time bytes 35..=41, over bytes 0..50.
    pub fn same_settings(&self, other: &[u8]) -> bool {
        self.0[..35] == other[..35] && self.0[42..50] == other[42..50]
    }

    pub fn to_hex(&self) -> String { /* 128 lowercase hex digits, as in the backup files */ }
    pub fn from_hex(text: &str) -> Result<ConfigRecord, String> { /* ... */ }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceBlock(pub [u8; RECORD_LEN]);

impl DeviceBlock {
    pub fn has_signature(&self) -> bool { self.0[..2] == [0xAA, 0x55] }
    pub fn vendor_id(&self) -> u16 { u16::from_le_bytes([self.0[21], self.0[22]]) }
    pub fn product_id(&self) -> u16 { u16::from_le_bytes([self.0[23], self.0[24]]) }
    /// 0x0112 for V0112.
    pub fn firmware_version(&self) -> u16 { u16::from_le_bytes([self.0[28], self.0[29]]) }
    pub fn screen_size(&self) -> (u8, u8) { (self.0[31], self.0[32]) }
}
```

The generic "edit" path of 5.2 must not expose setters for bytes 34, 46, 48 and 49; keep those `pub(super)`.

### 7.7 Transport

```rust
use std::time::Duration;

/// One HID interface, in the form of section 2.3: 64 bytes out and 8 bytes in, report ID first.
pub trait Transport {
    /// Send one report. Anything but a complete write is an error.
    fn write(&mut self, report: &[u8; REQUEST_LEN]) -> Result<(), UsbError>;
    /// Wait up to `timeout` for one input report. `Ok(None)` means the time ran out.
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, UsbError>;
    /// The pauses of section 2.6. The mock overrides this so tests do not sleep.
    fn pause(&mut self, d: Duration) { std::thread::sleep(d) }
}

#[cfg(feature = "hid")]
pub struct HidapiTransport { dev: hidapi::HidDevice }

#[cfg(feature = "hid")]
impl Transport for HidapiTransport {
    fn write(&mut self, report: &[u8; REQUEST_LEN]) -> Result<(), UsbError> {
        match self.dev.write(report) {
            Ok(n) if n == REQUEST_LEN => Ok(()),
            Ok(n) => Err(UsbError::Io(format!("wrote {n} of {REQUEST_LEN} bytes"))),
            Err(e) => Err(UsbError::Io(e.to_string())),
        }
    }

    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, UsbError> {
        let mut buf = [0u8; 64];
        let ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        match self.dev.read_timeout(&mut buf, ms) {
            Ok(0) => Ok(None),
            Ok(n) => Ok(Some(buf[..n].to_vec())),
            Err(e) => Err(UsbError::Io(e.to_string())),
        }
    }
}

/// What the device list shows for one keyboard.
#[derive(Clone, Debug)]
pub struct Found { pub path: std::ffi::CString, pub firmware_version: u16 }

#[cfg(feature = "hid")]
pub fn find(api: &hidapi::HidApi) -> Vec<Found> {
    api.device_list()
        .filter(|d| d.vendor_id() == VENDOR_ID && d.product_id() == PRODUCT_ID)
        .filter(|d| d.usage_page() == USAGE_PAGE)
        .filter(|d| d.interface_number() < 0 || d.interface_number() == INTERFACE)
        .map(|d| Found { path: d.path().to_owned(), firmware_version: d.release_number() })
        .collect()
}
```

The written byte count on Windows and the read framing on Windows and macOS belong to [VERIFY 1]; adjust inside this type only.

### 7.8 Link

`Link` owns the transport and is the only place that writes to it. Its public methods are the packets of section 4, with the bounds of section 6 built in. There is no public method that takes a `Command` and a position.

```rust
pub struct Link<T: Transport> { t: T, acknowledged: u64, stopped: bool }

impl<T: Transport> Link<T> {
    pub fn new(mut t: T) -> Result<Link<T>, UsbError> { /* drain: read(50 ms) until None; more than 16 reports is an error */ }

    fn exchange(&mut self, cmd: Command, pos: u32, payload: &[u8], timeout: Duration)
        -> Result<Reply, UsbError>
    {
        if self.stopped { return Err(UsbError::Stopped); }
        let result = (|| {
            let p = Packet::new(cmd, pos, payload)?;
            self.t.write(p.bytes())?;
            let t0 = std::time::Instant::now();
            match self.t.read(timeout)? {
                None => Err(UsbError::NoReply { sent: p.header(), waited: t0.elapsed() }),
                Some(got) => check_reply(&p, cmd, &got),
            }
        })();
        match &result {
            Ok(_) => self.acknowledged += 1,
            Err(UsbError::Invalid(_)) => {}          // nothing was sent
            Err(_) => self.stopped = true,           // rule 4: never send again
        }
        result
    }

    pub fn start(&mut self) -> Result<(), UsbError>;                       // 0x01
    pub fn finish(&mut self) -> Result<(), UsbError>;                      // 100 ms pause, then 0x02
    pub fn read_config(&mut self) -> Result<ConfigRecord, UsbError>;       // 16 x 0x05
    pub fn read_device_block(&mut self) -> Result<DeviceBlock, UsbError>;  // 16 x 0x03
    /// 0x01, 0x06 with 50 bytes at position 0, 100 ms, 0x02, 200 ms.
    pub fn write_config_raw(&mut self, payload: &[u8; CONFIG_WRITE_LEN]) -> Result<(), UsbError>;

    /// 0x24 at position 0: erases blocks 0-3. `first` is bytes 0..56 of the blob.
    pub fn erase_clock_and_begin(&mut self, first: &[u8; MAX_PAYLOAD], _ok: Confirmed) -> Result<Duration, UsbError>;
    /// 0x24 at 0 < pos, pos + len <= 0x40000.
    pub fn clock_data(&mut self, pos: u32, data: &[u8]) -> Result<(), UsbError>;

    /// 0x22 at position 0. Reads the config record first and returns `Mismatch` without sending
    /// the packet unless bytes 34 and 46 are both 0. The only code that builds this packet.
    pub fn erase_startup_and_begin(&mut self, first: &[u8; MAX_PAYLOAD], _ok: Confirmed) -> Result<Duration, UsbError>;
    /// 0x22 at 0 < pos, pos + len <= 0x220000.
    pub fn startup_data(&mut self, pos: u32, data: &[u8]) -> Result<(), UsbError>;

    /// 0x23. Returns how long the reply took.
    pub fn erase_slots(&mut self, _ok: Confirmed) -> Result<Duration, UsbError>;
    /// 0x21 at pos + len <= frames * 0x10000.
    pub fn slot_data(&mut self, pos: u32, data: &[u8], frames: usize) -> Result<(), UsbError>;
}

/// Proof at the call site that the user agreed to an erase. Made only by the GUI's confirm dialog.
#[derive(Clone, Copy)]
pub struct Confirmed(());
impl Confirmed { pub fn by_user() -> Confirmed { Confirmed(()) } }
```

### 7.9 Operations, progress, cancellation

```rust
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Stage(Stage),
    /// An erase packet was sent; the reply is expected after about `expected`.
    Erasing { blocks: u32, expected: Duration },
    /// Data phase: bytes acknowledged out of the total.
    Data { done: u64, total: u64 },
}

/// What an operation needs from its caller.
pub struct Hooks<'a> {
    pub progress: &'a mut dyn FnMut(Progress),
    /// Checked between data packets only.
    pub cancel: &'a AtomicBool,
    pub now: &'a dyn Fn() -> ClockTime,
    /// Must store the record durably before returning Ok. Called before any config write.
    pub save_backup: &'a mut dyn FnMut(&ConfigRecord) -> Result<(), String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Done {
    pub packets: u64,
    pub elapsed: Duration,
    /// How long the erase packet took to be acknowledged.
    pub erase_reply: Option<Duration>,
    pub cancelled: bool,
    /// The record as read back at the end, for operations that write it.
    pub config: Option<ConfigRecord>,
}

/// One screen frame: SCREEN_W * SCREEN_H RGB565 pixels, row-major. `compose::compose` returns this shape.
pub struct Frame(Vec<u16>);

impl Frame {
    pub fn new(pixels: Vec<u16>) -> Result<Frame, String> { /* length must be 32,400 */ }
    /// 64,800 bytes, high byte first: the form the flash holds.
    pub fn to_bytes(&self) -> Vec<u8> { self.0.iter().flat_map(|p| p.to_be_bytes()).collect() }
    pub fn from_bytes(bytes: &[u8]) -> Result<Frame, String> { /* 64,800 bytes */ }
}

pub struct SlotUpload<'a> {
    pub slot0: &'a [Frame],
    pub slot1: &'a [Frame],
    pub show: DisplayMode,
    pub interval_ms: u16,
}

pub fn read_info<T: Transport>(link: &mut Link<T>) -> Result<(DeviceBlock, ConfigRecord), UsbError>;

/// 5.2. `edit` is applied to the record just read, never to an older copy.
pub fn write_config<T: Transport>(link: &mut Link<T>, hooks: &mut Hooks, edit: &dyn Fn(&mut ConfigRecord))
    -> Result<Done, Failure>;

/// 5.7.
pub fn restore_config<T: Transport>(link: &mut Link<T>, hooks: &mut Hooks, backup: &ConfigRecord)
    -> Result<Done, Failure>;

/// 5.4.
pub fn replace_clock_artwork<T: Transport>(link: &mut Link<T>, hooks: &mut Hooks,
    art: &crate::artwork::Artwork, ok: Confirmed) -> Result<Done, Failure>;

/// 5.5. `frames.len()` must be 34.
pub fn replace_startup_animation<T: Transport>(link: &mut Link<T>, hooks: &mut Hooks,
    frames: &[Frame], ok: Confirmed) -> Result<Done, Failure>;

/// 5.6. Untested on hardware.
pub fn upload_slot_images<T: Transport>(link: &mut Link<T>, hooks: &mut Hooks,
    upload: &SlotUpload, ok: Confirmed) -> Result<Done, Failure>;
```

Key bodies:

```rust
/// Chunks of one region: (position, bytes). `base` is the position of `data[0]`.
fn chunks(base: u32, data: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    data.chunks(MAX_PAYLOAD).enumerate().map(move |(i, c)| (base + (i * MAX_PAYLOAD) as u32, c))
}

pub fn replace_clock_artwork<T: Transport>(link: &mut Link<T>, hooks: &mut Hooks,
    art: &Artwork, ok: Confirmed) -> Result<Done, Failure>
{
    let blob = art.to_blob().map_err(|e| fail(UsbError::Invalid(e), Stage::Preflight))?;
    let data = &blob[..CLOCK_SEND_LEN];
    (hooks.progress)(Progress::Stage(Stage::Preflight));
    link.read_config().map_err(|e| fail(e, Stage::Preflight))?;

    (hooks.progress)(Progress::Erasing { blocks: 4, expected: Duration::from_millis(1400) });
    let first: &[u8; MAX_PAYLOAD] = data[..MAX_PAYLOAD].try_into().unwrap();
    let erase_reply = link.erase_clock_and_begin(first, ok)
        .map_err(|e| fail(e, Stage::Erase).frozen().incomplete(Region::Clock))?;

    let mut cancelled = false;
    for (pos, chunk) in chunks(0, data).skip(1) {
        if hooks.cancel.load(Ordering::Relaxed) { cancelled = true; break; }
        link.clock_data(pos, chunk)
            .map_err(|e| fail(e, Stage::Data).frozen().incomplete(Region::Clock))?;
        report_every_so_often(hooks, pos as u64 + chunk.len() as u64, data.len() as u64);
    }
    link.finish().map_err(|e| fail(e, Stage::Finish).frozen())?;
    Ok(Done { cancelled, erase_reply: Some(erase_reply), /* ... */ })
}
```

`replace_startup_animation` follows 5.5 step by step. Its data loop is `frames.iter().enumerate().flat_map(|(k, f)| chunks(k as u32 * BLOCK, &f.to_bytes()))` with the first item taken out for the erase packet; assert, as the reference script does, that no later item has position 0. After the loop (also when cancelled) it calls `link.finish()` and then restores the config. Send `Progress::Data` at most every 50 ms or every 1 %, not per packet: there are about 500 packets a second.

How the existing types feed the operations:

| GUI section | Source in the crate | Operation |
|---|---|---|
| Home | – | `read_info` |
| Lighting | `ConfigRecord` setters | `write_config` |
| Time sync | – | `write_config` with an empty edit |
| Clock | `Editor::art` (`Artwork`, always the flattened document) → `Artwork::to_blob()` | `replace_clock_artwork` |
| Startup | 34 × `Vec<u16>` of 240 × 135 pixels → `Frame` | `replace_startup_animation` |
| Images | two lists of `Frame` | `upload_slot_images` |

`Artwork::parse` requires zero bytes after the last image. A chip written by 5.4 holds `FF` there instead, so a later chip dump would have to be zero-filled from 0x0308C8 before parsing. To avoid that, the padding could also be sent (1,131 more packets, the last one 8 bytes long so it ends exactly at 0x040000); the proven runs did not.

### 7.10 Background thread and the GUI

All device work happens on one worker thread. The GUI sends jobs and receives events over `std::sync::mpsc` channels.

```rust
pub enum Job {
    ReadInfo,
    WriteConfig(Box<dyn Fn(&mut ConfigRecord) + Send>),
    RestoreConfig(ConfigRecord),
    ReplaceClock(Box<crate::artwork::Artwork>, Confirmed),
    ReplaceStartup(Vec<Frame>, Confirmed),
    UploadSlots { slot0: Vec<Frame>, slot1: Vec<Frame>, show: DisplayMode, interval_ms: u16, ok: Confirmed },
}

pub enum Event {
    Progress(Progress),
    Info(DeviceBlock, ConfigRecord),
    Done(Done),
    Failed(Failure),
}

pub struct Worker {
    jobs: std::sync::mpsc::Sender<Job>,
    pub events: std::sync::mpsc::Receiver<Event>,
    cancel: std::sync::Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Worker {
    /// `open` finds and opens the keyboard for one job (the tests pass a mock).
    /// `wake` is called after every event so the GUI polls its receiver.
    pub fn spawn(
        open: Box<dyn Fn() -> Result<Box<dyn Transport + Send>, UsbError> + Send>,
        wake: std::sync::Arc<dyn Fn() + Send + Sync>,
        backup_dir: std::path::PathBuf,
    ) -> Worker;
    pub fn submit(&self, job: Job);
    pub fn cancel(&self) { self.cancel.store(true, Ordering::SeqCst); }
    /// Waits for the running job's closing steps. Call before the process exits.
    pub fn shutdown(self);
}
```

- The thread runs jobs one at a time. For each job it calls `open`, drains, runs the operation and closes the device again. Nothing holds the device between jobs, so a replug in between needs no handling. (`Link<Box<dyn Transport + Send>>` needs a forwarding `impl Transport for Box<dyn Transport + Send>`.)
- `HidDevice` is `Send` but must stay on the worker thread; create the `HidApi` there too.
- The `save_backup` hook writes the JSON of 5.7 into `backup_dir` with the same write-to-temporary-then-rename pattern as `project::write_atomically`. For the startup job the worker also writes the pending-restore file there and removes it when the job returns `Ok`.
- GUI side: Rune's `AppSpec` has `setup: Option<fn(&mut S, Waker)>`, "called once at startup with a waker other threads use when new data arrives", with `Waker = Arc<dyn Fn() + Send + Sync>`, and the existing `poll` hook returns true when state changed. This was read in the Rune source at the revision pinned in `Cargo.toml` and not tried [VERIFY 13]. The fit: keep the waker from `setup`, pass it to `Worker::spawn`, and drain `worker.events` with `try_recv` in `app::poll`.
- Confirmation uses the pattern already in `app.rs` (`Pending`, `request`, `confirm_pending`): add pending variants for the three erasing jobs and create `Confirmed::by_user()` only in the confirm handler.
- `on_close_request` must return `CloseResponse::Defer` while a job is running, then cancel and wait for it, as it already defers for unsaved changes.
- While a job runs, disable everything else that would submit a job.

### 7.11 The mock keyboard

`MockKeyboard` implements `Transport` and models the firmware as described in section 4, so every operation can be tested without hardware:

```rust
pub struct MockKeyboard {
    pub flash: Vec<u8>,              // 8 MB, starts as given (default all FF)
    pub record: [u8; 64],            // the stored config record
    pub ram: [u8; 64],               // the firmware's RAM copy
    pub device_block: [u8; 64],
    pub frozen: bool,                // freeze flag
    pub erased: Vec<u8>,             // every block erased, in order
    pub clock_sets: Vec<[u8; 7]>,    // bytes 35..=41 each time the clock was set
    pub config_writes: usize,
    pub written: Vec<[u8; 64]>,      // every report received
    pub pauses: Vec<Duration>,
    pub violations: Vec<String>,     // a write while a reply was unread, a bad report ID, an unknown command
    replies: std::collections::VecDeque<Vec<u8>>,
    faults: Vec<(usize, Fault)>,     // by index of the report written
}

pub enum Fault {
    NoReply,              // execute the command, send nothing
    Garbage(Vec<u8>),     // reply with these bytes
    Status(u8),           // echo with byte 7 replaced (FF or FE)
    WriteError,           // the write itself fails
    IgnoreConfigWrite,    // acknowledge 0x06 but keep the old record
    KeyPress(usize, u8),  // before replying, the "user" changes a record byte, as the keyboard's keys do
}
```

Behaviour per report (`cmd` = byte 3, `len` = byte 4, `pos` = bytes 5–7, `data` = bytes 8…):

| `cmd` | Model |
|---|---|
| byte 0 ≠ `04` | Ignored, no reply; add a violation |
| `0x01` | Echo |
| `0x02` | `frozen = false`; echo |
| `0x03`, `0x05` | If `pos <= 63`: copy `len` bytes of the block from `pos` over the start of `data` (bytes past the block read as `FF`). Reply = request bytes 0–3 followed by `data[0..4]` |
| `0x06` | If `pos <= 63`: when `pos == 0` the record becomes 64 × `FF`; then AND `len` bytes into it at `pos`; `config_writes += 1`. Then reload: if bytes 35, 36 or 37 differ from `ram`, push bytes 35–41 to `clock_sets`; `ram = record`. Echo |
| `0x21` | If `0x260000 + pos < 0x800000`: AND `data` into the flash there. Echo |
| `0x22` | If `pos == 0`: erase blocks 4 … 37 + `ram[34]` + `ram[46]` (stop at 127), `frozen = true`. Then if `0x040000 + pos < (38 + ram[34] + ram[46]) × 0x10000`: AND `data` into the flash at `0x040000 + pos`. Echo |
| `0x23` | If not `frozen`: erase blocks 38 … 37 + `min((ram[34] + ram[46]) mod 256, 90)`, `frozen = true`. Echo either way |
| `0x24` | If `pos == 0`: erase blocks 0–3, `frozen = true`, AND `data` at 0. Else if `pos < 0x040000`: AND `data` at `pos`. Echo |
| other | Echo with byte 7 = `FF`; add a violation |

Programming is a bitwise AND and erasing fills a block with `FF`, as in real flash. A test therefore notices a missing erase: the flash ends up different from the data sent. The mock's `read` pops the queued reply or returns `None`; `pause` records the duration and returns at once.

## 8. Test plan

### 8.1 Golden packets (unit tests, exact bytes)

`packet(cmd, pos, payload)` must produce these 64-byte reports: the 8 header bytes shown, then the payload, then zeros. All were computed with the reference packet function of the working Python scripts; G8 and G2 match bytes captured on hardware.

| ID | Command | Position | Payload | Header bytes 0–7 |
|---|---|---|---|---|
| G1 | `0x01` | 0 | none | `04 01 00 01 00 00 00 00` |
| G2 | `0x02` | 0 | none | `04 02 00 02 00 00 00 00` |
| G3 | `0x05` | 0 | 4 × `00` | `04 09 00 05 04 00 00 00` |
| G4 | `0x05` | 60 | 4 × `00` | `04 45 00 05 04 3C 00 00` |
| G5 | `0x03` | 0 | 4 × `00` | `04 07 00 03 04 00 00 00` |
| G6 | `0x06` | 0 | the 50 bytes of section 4.5 | `04 9D 04 06 32 00 00 00` |
| G7 | `0x06` | 0 | G6's payload with bytes 34 and 46 set to `00` | `04 43 04 06 32 00 00 00` |
| G8 | `0x24` | 0 | bytes 0–55 of `DEFAULT_BLOB` | `04 CB 12 24 38 00 00 00` |
| G9 | `0x24` | 0x000038 | bytes 56–111 of `DEFAULT_BLOB` (28 × `03 B2`) | `04 60 14 24 38 38 00 00` |
| G10 | `0x24` | 0x030890 | bytes 0x030890–0x0308C7 of `DEFAULT_BLOB` | `04 53 2F 24 38 90 08 03` |
| G11 | `0x22` | 0 | 56 × `00` | `04 5A 00 22 38 00 00 00` |
| G12 | `0x22` | 0x000038 | 56 × `00` | `04 92 00 22 38 38 00 00` |
| G13 | `0x22` | 0x00FD18 | 8 × `00` | `04 3F 01 22 08 18 FD 00` |
| G14 | `0x22` | 0x020000 | 56 × `00` | `04 5C 00 22 38 00 00 02` |
| G15 | `0x22` | 0x21FD18 | 8 × `00` | `04 60 01 22 08 18 FD 21` |
| G16 | `0x23` | 0 | none | `04 23 00 23 00 00 00 00` |
| G17 | `0x21` | 0 | 28 × `F8 00` | `04 79 1B 21 38 00 00 00` |
| G18 | `0x21` | 0x010000 | 28 × `F8 00` | `04 7A 1B 21 38 00 00 01` |
| G19 | `0x21` | 0x00FD18 | 4 × `F8 00` | `04 1E 05 21 08 18 FD 00` |
| G20 | `0x21` | 0x59FD18 | 4 × `F8 00` | `04 77 05 21 08 18 FD 59` |

G13 is the last chunk of startup frame 0, G15 the last chunk of startup frame 33, G20 the last chunk of slot frame 89: the highest positions each command ever uses.

Further unit tests:

- `checksum`: an all-`FF` payload with the highest position gives no overflow; the full 64 bytes of G6 and G8 match sections 4.5 and 3.4.
- `Packet::new` rejects 57 payload bytes and position 0x1000000.
- `check_reply`: an echo → `Echo`; for G3 the reply `04 09 00 05 00 11 08 00` → `Data([00, 11, 08, 00])`; for G4 the reply `04 45 00 05 FF FF FF FF` → `Data` (not an error, although byte 7 is `FF`); for G16 the reply `04 23 00 23 00 00 00 FF` → `Rejected { status: 0xFF }`; a 7-byte reply, a wrong checksum byte, a wrong command byte, and `04 02 00 02 00 00 00 01` for G2 → `BadReply`.
- `ClockTime { year: 26, month: 12, day: 3, weekday: 4, hour: 18, minute: 59, second: 10 }.to_bytes()` = `10 59 18 04 03 12 26`.
- `ConfigRecord`: take the record as it was before the write of section 4.5 (below; from the same log). `write_payload(the ClockTime above, [0x00, 0x0B])` equals G6's payload; with bytes 34 and 46 zeroed first it equals G7's. From the read-back dump of section 4.4: mode `Clock`, frames (73, 17), interval 100, VIA protocol 11, time 2026-12-03 18:59:10 weekday 4. `is_blank` is true for 64 × `FF` and false for both dumps. Hex round trip against the backup-file form.

  ```
  00 11 08 00 00 00 FF 00 68 2A 00 00 00 00 00 00
  00 00 02 00 FF 00 00 00 00 00 00 00 01 09 02 00
  06 00 49 13 52 15 04 03 12 26 00 64 00 01 11 1E
  FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF
  ```
- `DeviceBlock` from the dump of section 4.6: signature true, 0x320F, 0x5055, version 0x0112, screen (240, 135).
- `Frame`: 32,400 pixels of 0xF800 serialise to 64,800 bytes starting `F8 00`; wrong lengths are rejected.
- Chunking: 64,800 bytes give 1,158 chunks, the last of 8 bytes at offset 64792; the clock data gives 3,551 chunks, all 56 bytes, the last at 0x030890.

### 8.2 Operations against the mock

For every operation, the success case checks the mock's final state, the exact sequence of command bytes in `written`, the pauses, and `violations.is_empty()`.

| Operation | Success case | Failure cases |
|---|---|---|
| Read config, read device block | Returns the mock's block; 16 reports, positions 0–60 | `NoReply` at report 7: error, exactly 8 reports written. A reply with a wrong command byte: `BadReply`, nothing further written. Stale reports queued before the start are drained and do not disturb the first exchange |
| Write config | Sequence `01 06 02` between two reads; the `0x06` has length 50; record bytes 48–49 unchanged for mock tails `00 0B` and `FF FF`; `clock_sets` has one entry equal to the injected `now`; a backup was saved before report 17 | Blank record: `BlankConfig`, no `0x06`. Backup hook fails: `Backup`, no `0x06`. `IgnoreConfigWrite`: `Mismatch`. `NoReply` on `0x06`: stops, no `0x02`. An edit that touches byte 34 is refused. Mode 1 with N0 = 0 is refused |
| Replace clock | `erased == [0, 1, 2, 3]`; flash 0–0x0308C7 equals the blob; flash from 0x040000 untouched; exactly one report with `cmd 0x24` and position 0; last report is `0x02`; `frozen == false`; 3,552 + 16 reports | `NoReply` on the first `0x24`: nothing further written, `Failure` says frozen and incomplete. `NoReply` mid-data: same, and no `0x02`. Cancel after 100 chunks: `0x02` sent, `cancelled == true`, flash partly written. `Status(0xFF)` on a data packet: `Rejected` |
| Replace startup (mock starts with counts 73 and 17 and non-`FF` data in blocks 38–127) | `erased == 4..=37`; **blocks 38–127 unchanged**; flash of each frame block equals the frame; record at the end equals the original apart from the time; `config_writes == 2`; exactly one `0x22` with position 0, and it comes after a read that shows counts 0 | `IgnoreConfigWrite` on the zeroing write: `Mismatch`, **`erased` is empty**. `KeyPress(2, …)` between zeroing and read-back: stops before the erase, `erased` is empty. `NoReply` on the erase packet: no further reports; `Failure` has `config_changed`, `screen_frozen`, `incomplete == Some(Startup)` and the backup. `NoReply` mid-data: no `0x02`, no config write. Cancel mid-data: `0x02` sent and the config restored. Failure of the final config write: `Failure` at `RestoreConfig` with the backup. Counts already 0 at the start: no config writes at all. Wrong frame count or size: `Invalid` before anything is written |
| Upload slots (N0 = 2, N1 = 3) | Sequence: reads, `01 06 02`, reads, `23`, `01`, 5 × 1,158 × `21`, `02`; `erased == 38..=42`; slot 1's first frame is at flash 0x280000; the 500 ms pause follows the first `0x21`; record has mode, counts, interval | 91 frames: `Invalid`. Mode 2 with N1 = 0: `Invalid`. Mock left `frozen` before the start: the operation's `0x02` after the config write clears it and the erase still happens (assert `erased` is not empty). `NoReply` on `0x23`: nothing further written |
| Restore config | Bytes 0–47 from the backup except the time; bytes 48–49 from the keyboard's current record | As write config |
| Worker | Jobs run in order; events arrive; `wake` is called; `cancel` reaches a running job; `shutdown` returns only after the job's closing steps | – |

One property test over all operations with random fault positions: after any single `NoReply`, `written.len()` is exactly the faulted index + 1, and no report with `cmd 0x22` and position 0 was ever written while `ram[34] + ram[46] != 0`.

### 8.3 Manual hardware checklist

In this order. Each step that writes needs the user's go-ahead at that moment. Stop at the first surprise.

1. **Nothing sent.** `cargo test` passes. Dump the packets each operation writes to the mock and compare the clock and startup sequences with the packet counts and sample headers that `restore_clock_and_startup.py` and `flash_startup_only.py` print in a dry run (without `--send` they read sysfs only and open no device node).
2. **Enumerate only.** List devices without opening one: exactly one entry with usage page 0xFF1C and interface 3.
3. **Read the device block.** Expect the dump of section 4.6 (bytes 28–29 may differ with the firmware version).
4. **Read the config record** and save a backup. Compare with `python3 -I flash_startup_only.py HIDRAW --read-config`.
5. **Read both 100 times in a loop.** Every reply well-formed, about 2 ms each. On Windows and macOS this is where [VERIFY 1–3] are settled.
6. **Time sync** (config write with no change). Read-back matches; bytes 48–49 unchanged; the screen clock shows the PC's time.
7. **One lighting change and back** (for example brightness).
8. **Replace the clock artwork with the unmodified default artwork.** Proven operation, same data as on the chip. First reply after about 1.4 s. Replug; the clock is complete.
9. **Replace the clock artwork with an edited one.** Replug; check the edit.
10. **Replace the startup animation.** Erase reply after about 11.7 s (well above 20 s is the alarm). Replug; the animation plays; both image slots still show their images; the config read shows the original counts.
11. **Cancel test**: start step 10 again and cancel during the data. The config is restored and the screen runs. Then repeat step 10 to completion.
12. **Slot upload, untested.** Only with explicit approval, ideally on a keyboard whose images do not matter. Small first: N0 = 1, N1 = 1. Note the `0x23` reply time. Check both slots on the screen, then a larger upload.
13. **Slot 0 alone (5.6.1), untested.** After step 12 has worked. Replace slot 0 with as many frames as it has; note the `0x23` reply time against step 12's (it should be that of N0 blocks, not N0 + N1); check that slot 1 still shows its own images.

## 9. Open questions

### 9.1 Not determined

- Firmware versions other than V0104, V0111 and V0112. At least one more exists in the field (V0105, on the project's spare keyboard) and has not been analysed. Read the version first (USB `bcdDevice`, or device block bytes 28–29) and treat any version outside the three as unverified: reads only, until its behaviour is known.
- What config byte 0's values 0 and 1 stand for, which direction each value of byte 4 means, and the purpose of byte 26. The meaning of device block bytes 2–20, 25–27, 30, 33 and 36–63 (the firmware never reads them).
- Which lighting bytes take effect at once after a `0x06` write (byte 1 restarts the effect; the rest was not traced), and whether the firmware accepts colours in bytes 6–8 that are not on its colour wheel.
- Whether the RAM copy of the time bytes follows the running clock; hence what a config write with an unchanged time does.
- Backlight saturation changed on the keyboard without a visible change in the record during one test, although the code stores it in byte 47. Not explained.
- The real duration of the `0x23` erase.
- Whether the 2.4 GHz dongle exposes the same interface (the vendor tool has a second mode with 24-byte payloads and 5 s timeouts that is probably for it).
- Whether a 90-frame upload can be made faster. The round trip of 2 ms is two 1 ms polling intervals; sending without waiting for replies is untested and unsafe to try casually.
- Whether a factory tool exists that uses `0x22` and `0x24`, and what sequence it sends. The sequences here were derived from the firmware and then proven.

### 9.2 To verify

1. **[VERIFY 1]** Report framing through `hidapi` on Windows and macOS: 64 bytes written with the ID first and that count returned; 8 bytes read with the ID first.
2. **[VERIFY 2]** `hidapi` enumeration on each platform: usage page 0xFF1C and interface number 3 are reported as in section 2.2 (read from the crate source, not run).
3. **[VERIFY 3]** Windows and macOS in general: the interface opens without a driver or special permission; macOS Input Monitoring.
4. **[VERIFY 4]** The narrower udev rule of section 2.4. Only the `MODE="0666"` rule is known to work.
5. **[VERIFY 5]** That `hidapi` builds in this project with the chosen feature (`linux-native-basic-udev`, or the default after installing libudev's development files), on each platform.
6. **[VERIFY 6]** That `0x02` alone makes the screen run again, and that a replug clears the freeze flag (both from code; the screen was always judged after a replug).
7. **[VERIFY 7]** Whether the pauses (100 ms, 200 ms, 500 ms) are needed.
8. **[VERIFY 8]** Commands `0x23` and `0x21` and the whole of sections 5.6 and 5.6.1 on hardware, including the `0x23` reply time and a threshold for "replied too early".
9. **[VERIFY 9]** Whether new clock artwork or new slot images appear completely without a replug (for example after the display reset that a config write with a changed byte 33 causes).
10. **[VERIFY 10]** The error replies: `FF` is from code; `FE` is known only as a value the vendor tool checks. Neither has been seen, and neither should be provoked.
11. **[VERIFY 11]** Read behaviour outside length 4 and positions 0–60 (derived from code; not needed).
12. **[VERIFY 12]** What bytes 50–63 are for, whether `FF` there matters, and the two-packet 64-byte write.
13. **[VERIFY 13]** The Rune `setup`/`Waker` and `poll` wiring of section 7.10 (read in the toolkit source at the pinned revision, not tried; the GUI is being ported).
14. **[VERIFY 14]** Firmware V0104 and V0111: identical handlers by code comparison only. On V0104 bytes 48–49 have no meaning and stay `00`; the rule "write back what was read" covers that, untested.

## Sources

Reverse-engineering notes in `../firmware/docs/` (relative to this crate): `stock-screen-flash-usb.md` (protocol, handlers, hardware sessions in sections 14–18), `stock-screen-flash-layout.md` (flash map, slot rule), `stock-image-upload.md` (vendor tool sequence), `stock-config-bytes.md` and `stock-config-vs-via.md` (config record), `stock-commands-by-version.md` (V0104/V0111/V0112 comparison), `stock-peripheral-map.md` (USB descriptors), `logs/` (raw outputs).

Reference implementations that were run on the keyboard, in the project root: `flash_startup_only.py` (config read and write, startup animation, the safe sequence), `restore_clock_and_startup.py` (clock artwork), `watch_config.py` (reads with `0x05` and `0x03`), `fix_config_tail.py` (50-byte config write). `gmk87_screen.py` is not a reference (section 5.6).
