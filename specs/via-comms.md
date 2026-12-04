# GMK87 VIA interface: USB protocol and Rust implementation outline

Written 2026-12-03. Nothing was sent to a keyboard while writing this file, and no device node was opened.

Companion to `usb-comms.md` (the screen interface, USB interface 3). This file covers USB **interface 1**, the raw-HID interface on which the stock firmware speaks its own version of the VIA protocol. It can be read without the other file. Where the two share something, the essentials are repeated here and the matching section of `usb-comms.md` is named.

## 0. Conventions

- **Byte dumps** are uppercase two-digit hex without prefix, separated by spaces: `01 00 0B`. Bytes are numbered from 0.
- **Numbers, addresses and command codes in prose** carry a `0x` prefix (`0x12`, `0x84000`). Everything else is decimal.
- Multi-byte fields in VIA packets are **big-endian** (high byte first): offsets, key codes. This is the opposite of the screen protocol.
- "Packet" means the 32 bytes of a VIA request or reply. "Report" means what is handed to the operating system, which on some platforms has one more byte in front (section 2.3).
- `cfg[n]` is byte n of the keyboard's 64-byte config record (section 1.3); the firmware works on a copy in RAM.
- **Status labels** on facts:
  - **[HW]** proven on hardware: sent to a real keyboard by this project's scripts, with the result observed.
  - **[CODE]** read from code (firmware disassembly, a crate's source, the vendor's VIA files) and not exercised here.
  - **[ASSUMED]** a design choice or an inference with no direct evidence.
  - **[VERIFY n]** must be checked before it is relied on. All of these are collected in section 9.2.
- "The keyboard" means the stock firmware. **Sections 1 to 8 describe firmware V0112 and V0111**, whose VIA code is the same instruction for instruction [CODE]. **V0104 behaves differently in many commands**; each command subsection has a "V0104" line, and section 10 has the full comparison. The one hardware result comes from a keyboard running V0112. Other versions exist (V0105 at least) and are unanalysed: section 10.5.
- "Standard VIA" means the protocol as the QMK firmware and the VIA app define it. Statements about it are from general knowledge, not re-checked for this file. The stock firmware deviates from it in many places; never fill a gap in this file from the VIA documentation.

## 1. Purpose, scope, status

### 1.1 Purpose

This file specifies how a PC program talks to the ZUOYA GMK87 keyboard (USB ID 320F:5055) over its USB interface 1 and outlines how to implement that in Rust inside this crate (`gmk87_assets` library plus the `gmk87-asset-editor` GUI). With it the editor can:

- read the protocol version the keyboard reports, which also tells which lighting dialect it speaks;
- read the whole key map (4 layers of 120 keys) and change single keys;
- remap the two rotation directions of the knob;
- read and set four lighting values (brightness, effect, speed, colour) without a flash write, and ask the keyboard to save them;
- read and write the macro buffer;
- read the live state of the key matrix (a key tester).

The key map, the knob mapping, the macros and the live matrix can be reached **only** through this interface. The lighting values are also in the config record that interface 3 reads and writes, which is the proven path [HW] (section 5.11).

Out of scope: the screen interface (interface 3, `usb-comms.md`), firmware update, the 2.4 GHz dongle and Bluetooth, the VIA app's JSON definition files, and custom firmware.

### 1.2 What has been exercised

**One command has been sent to a keyboard: `0x01`, twice** [HW]. Everything else in this file is read from the firmware code and has never been sent by this project.

| Command | Name here | Status |
|---|---|---|
| `0x01` | Get protocol version | **[HW]** Sent twice on 2026-12-03 with `via_version.py`. Reply `01 00 FF` + 29 zeros while config byte 49 was `FF`; reply `01 00 0B` + 29 zeros after byte 49 had been written back to `0B` through the screen interface |
| `0x02` | Get key matrix state | [CODE] |
| `0x05` | Set one key code | [CODE] |
| `0x07` | Set lighting value | [CODE] |
| `0x08` | Get lighting value | [CODE] |
| `0x09` | Save lighting (request) | [CODE] |
| `0x0C` | Macro count | [CODE] |
| `0x0D` | Macro buffer size | [CODE] |
| `0x0E` | Macro buffer read | [CODE] |
| `0x0F` | Macro buffer write | [CODE] |
| `0x10` | Macro reset (does nothing) | [CODE]. Not used by this file |
| `0x11` | Layer count | [CODE] |
| `0x12` | Key map read | [CODE] |
| `0x13` | Key map "buffer write" (acts as `0x05`) | [CODE]. **Never send** |
| `0x14` | Knob key code read | [CODE] |
| `0x15` | Knob key code write | [CODE] |
| any other | – | Fixed "not implemented" reply [CODE]. **Never send** |

The two `0x01` exchanges also prove [HW]: the interface is found by its report descriptor; a write of report number 0 plus 32 bytes to the Linux hidraw node is accepted; the reply is 32 bytes with no report number in front; reply byte 2 is config byte 49.

Nothing has been tested on V0104 or V0111. A fourth version, V0105, exists and has not been analysed at all (section 10.5).

### 1.3 What the commands act on

All of it is in the main chip's own flash and RAM; none of it is in the screen flash [CODE].

| Data | In RAM | In flash | Written by | Also reachable through interface 3? |
|---|---|---|---|---|
| **Key map**: 4 layers × 120 keys × 2 bytes (high byte first) = 960 bytes | one 240-byte array per layer | one append log per layer in the 4 KB sectors 0x84000, 0x85000, 0x86000, 0x87000. A record is the whole 240-byte layer; 16 records fit, then the sector is erased | `0x05`, `0x15` (and `0x13`) | No |
| **Macros**: one 512-byte buffer for 16 macros | a staging buffer that `0x0F` fills, and a separate play buffer that is reloaded from flash when a macro key is pressed | append log in sector 0x8A000. A record is 512 bytes; 7 records fit, then the sector is erased | `0x0F` | No |
| **Lighting values** | config record copy, bytes 1, 2, 3, 6–9 and 47 | the config record log at 0x83000 (64-byte records, 60 per sector) | `0x07` changes RAM only; `0x09` asks for a save, which happens about 3 s later | **Yes**: screen command `0x05` reads the stored record, `0x06` writes it |
| **VIA mode** | config record byte 49 | same log | not writable through VIA. A key code (0x5F8A) or a screen-interface config write changes it | Yes (byte 49) |
| **Key matrix state** | 16 bytes, 2 per row | – | the key scan | No |

The config record is the same 64-byte record that `usb-comms.md` section 4.4 lists byte by byte. The bytes this interface touches:

| Byte | Meaning | Values | VIA access |
|---|---|---|---|
| 1 | Backlight effect | 0–18 (table in section 4.11) | get, set |
| 2 | Backlight brightness | 0 (dark) – 9 (full) | get, set |
| 3 | Backlight speed | 0 (fastest) – 4 (slowest) | get, set (inverted, section 4.11) |
| 5 | Backlight colour mode: `FF` rainbow, `00` single colour from bytes 6–8 | | **not touched** by the colour command |
| 6–8 | Backlight colour: red, green, blue | | set (from a 9-row palette) |
| 9 | Colour index. The keyboard's own colour key uses it as a position 0–45 on its colour wheel; the VIA colour command writes its "hue" byte here unchanged | | get, set |
| 47 | 255 − backlight saturation | `00` full colour – `FF` white | get, set |
| 49 | VIA protocol version the keyboard reports, and the mode switch | `0B` (11) factory; `09` after the "VIA V2 V3" key | get (command `0x01`) |

Two facts about the record matter throughout:

- **`0x07` changes the RAM copy only.** A screen-interface read (`0x05` there) returns the *stored* record, so it does not show a VIA change until the record has been saved [CODE].
- **A screen-interface config write (`0x06` there) reloads the RAM copy from the newly stored record**, so lighting values set through VIA and not yet saved are lost [CODE].

## 2. Transport

### 2.1 The device and its interfaces

Same device as `usb-comms.md` section 2.1: USB 2.0 full speed, vendor 0x320F, product 0x5055, `bcdDevice` = firmware version (0x0104, 0x0111, 0x0112). Four HID interfaces [CODE: descriptors in the firmware image; the interface 1 report descriptor was also read from sysfs on the development machine, HW]:

| Interface | Use | Usage page / usage | Endpoints |
|---|---|---|---|
| 0 | Boot keyboard | 0x0001 / 0x06 | EP1 IN |
| **1** | **Raw HID (VIA)** | **0xFF60 / 0x61** | **EP4 IN interrupt, 32 bytes, 1 ms; EP6 OUT interrupt, 32 bytes, 1 ms** |
| 2 | N-key rollover, media keys, mouse, firmware update | several | EP2 IN |
| 3 | Screen protocol (`usb-comms.md`) | 0xFF1C / 0x92 | EP5 OUT, EP3 IN |

Interface 1 report descriptor (34 bytes), identical in V0104, V0111 and V0112 [CODE]; as read from the keyboard [HW]:

```
06 60 FF 09 61 A1 01 09 62 15 00 26 FF 00 95 20
75 08 81 02 09 63 15 00 26 FF 00 95 20 75 08 91
02 C0
```

That is: one application collection with a 32-byte input report and a 32-byte output report, and **no report ID** (there is no `85 xx` item).

The keyboard must be in wired USB mode (connection slider in the USB position). The firmware also runs this handler in 2.4 GHz mode through a second path [CODE]; that path is not covered here. In the third connection mode (Bluetooth, by inference from the vendor's key names) the handler returns at once and nothing is answered [CODE].

### 2.2 Finding the interface

Never identify the interface by its position in a list or by a device node number. On the development machine the VIA interface was `hidraw2` and the screen interface `hidraw4` [HW]; the numbers change between boots and machines.

**Linux, sysfs** (what `via_version.py` does) [HW]. For each `/sys/class/hidraw/hidrawN`:

1. `device/uevent` contains the line `HID_ID=0003:0000320F:00005055`.
2. `device/report_descriptor` starts with `06 60 FF 09 61`.
3. The descriptor contains no `85` report-ID item. (The script stops if it finds the byte `85` anywhere in the descriptor.)

Reading these files does not open the device node. Exactly one node must match.

**hidapi (all platforms)**: enumerate vendor 0x320F / product 0x5055 and keep the entry with `usage_page == 0xFF60` and `usage == 0x61`. Use `interface_number == 1` as a second check where the backend reports it. Which backends report these fields is the same as in `usb-comms.md` section 2.2 (the hidraw backends on Linux, the Windows and the macOS backends do; the libusb backends do not report the usage page) [CODE: crate source] [VERIFY 2].

If more than one keyboard matches, do not guess: refuse, or make the user pick. An operation that uses both interfaces (section 5.11) must use the two interfaces of the same keyboard; with the "exactly one keyboard" rule that is automatic.

The firmware version comes from the same enumeration: `bcdDevice` (hidapi `release_number()`), section 10.4.

Windows and macOS have never been tried with this keyboard [VERIFY 3].

### 2.3 Report framing

The interface has no report ID. Operating-system HID interfaces still want a report number in front of every output report, and it must be 0.

| | Linux hidraw | `hidapi` crate 2.6.7 |
|---|---|---|
| Write | One `write()` of **33 bytes**: byte 0 = `00` (the report number), then the 32 packet bytes. This is what `via_version.py` did, and the keyboard answered [HW]. The script does not look at the return value; the kernel is expected to return 33 [ASSUMED] | `write(&buf)` with the same 33 bytes: "the first byte must contain the Report ID; for devices which only support a single report, this must be set to 0x0" [CODE: crate docs]. Linux hidraw backends pass the 33 bytes to `write()` unchanged. The macOS backend removes the leading `00` itself and returns the length it was given (33). The bundled-C Windows backend returns the count the system reports; the `windows-native` backend returns **0** when the write completes at once [CODE: crate source, not run] |
| Read | One `read()` returns **32 bytes**, the packet, with nothing in front [HW: the log shows "(32 bytes)"] | "The first byte will contain the Report number if the device uses numbered reports": this one does not, so 32 bytes. Windows puts a `00` in front of the report; both Windows backends remove it when the first byte is `00` [CODE: crate source]. So 32 bytes on every platform |

Proven on Linux with a direct hidraw node [HW]. Through `hidapi`, on any platform, the framing is read from the crate's source only [VERIFY 1].

The protocol layer is specified against **32 bytes out, 32 bytes in**. The transport adds the leading `00` on writes and must hand back exactly the 32 packet bytes on reads.

Rules that follow from the firmware's receive code [CODE]:

- **Always send all 32 bytes.** Once the first `0x01` has been processed the firmware reads the endpoint itself: it copies as many bytes as arrived over its packet buffer and leaves the rest of the buffer as it was, which is the previous reply. A packet of length 0, or longer than 32, copies nothing, and the firmware then **processes the previous buffer again** as if it were a new request.
- Never write the 32 packet bytes without the leading `00`. The first byte handed to the HID layer is taken as the report number. Only the form `00` + 32 bytes is proven.
- **Always read the reply.** The firmware sends a reply by retrying in a loop until the endpoint has room [CODE]. While it retries it does nothing else: no key scan. Keep the device open and read each reply before the next request.

### 2.4 Permissions

Same as `usb-comms.md` section 2.4. The udev rule in use on the development machine gives every local user read/write access to all four hidraw nodes of the keyboard, which is what let `via_version.py` open the VIA node [HW]:

```
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="320f", ATTRS{idProduct}=="5055", MODE="0666"
```

A narrower rule would have to name interface 1 as well as interface 3 (`ATTRS{bInterfaceNumber}=="01"`), not tried [VERIFY 4].

### 2.5 Exchange discipline

1. **One request, one reply.** Write one report, then read until its reply arrives or the timeout expires. Never write while a reply is outstanding. The firmware handles one packet per main-loop pass and sends the reply when the handler has finished, flash programming included [CODE].
2. **Every handled or unhandled command produces exactly one reply** in wired mode [CODE]. There are no unsolicited reports on this interface [CODE: the reply code is the only sender on endpoint 4 that was found].
3. **No sequence numbers and no retries.** A reply is the request buffer sent back, so it names the request only by its content. Never resend a request whose reply did not arrive: `0x05`, `0x0F` and `0x15` change flash each time they are processed.
4. **Drain before each operation.** After opening, read with a short timeout until a read times out, and discard what arrived [HW: `via_version.py` uses 50 ms and saw no stale report]. Treat more than a handful of stale reports as a sign that another program is using the interface (section 2.7).
5. **A reply is checked, not searched for.** The first report read after a write must be the reply (section 3.3). Anything else stops the operation.
6. **Stop on the first failure.** After a missing or unexpected reply nothing more is sent on this connection.
7. **One thread, one device at a time.** VIA operations and screen-interface operations must not run at the same time: during a screen-flash erase the keyboard's main loop does not run for up to 12 seconds (`usb-comms.md` section 2.5), and a VIA request sent then gets no reply in time. Run both kinds of work on the same worker thread, one job after the other.

### 2.6 Timeouts and pacing

No VIA round trip has been timed. `via_version.py` waited at most 3 s and both replies arrived [HW]. The screen interface answers in about 2 ms [HW], and both interfaces are polled every 1 ms, so the same order of magnitude is expected here [ASSUMED] [VERIFY 5].

| Wait | Value to use | Basis |
|---|---|---|
| Drain | read with 50 ms timeout until one times out | script [HW] |
| Reply to any command | 5 s | [ASSUMED]: the script's 3 s plus margin for the commands that program or erase flash (`0x05`, `0x0F`, `0x15`: one 240- or 512-byte program, and at times a 4 KB sector erase first). Their duration is not known [VERIFY 5] |
| After `0x09`, before the save can be relied on | 4 s | the save happens about 3 s after the last `0x09` [CODE: 60 counts of 50 timer ticks; tick length 1 ms inferred] [VERIFY 6] |
| Between two polls of `0x02` | at least 20 ms | [ASSUMED]: the key scan runs every 2 ms and a change is reported after about 6 ms [CODE], so faster polling gains nothing |
| Between two `0x05` / `0x15` writes | none needed by the code | each reply comes after the flash write [CODE] |

A timeout only ever stops the operation. Nothing is resent.

Flash wear and time [CODE for the counts, the rest ASSUMED]: every `0x05` or `0x15` programs a whole 240-byte layer record, and every 16th one on the same layer erases that layer's sector. Rewriting all 480 keys one by one would be 480 programs and 30 erases. Write only the keys that differ.

### 2.7 Other programs on the interface

- The VIA app (in a browser through WebHID, or as a desktop program) uses this same interface. Linux hidraw does not give exclusive access [CODE: general platform behaviour]. Two programs would each see the other's replies, and since a reply carries no address, each could take the other's reply for its own.
- Before a VIA operation the GUI should tell the user to close the VIA app. The code's defence is rules 4 to 6 of section 2.5: stale reports at the start, or a reply that does not match its request, stop the operation.
- A keyboard that reports a protocol version other than 9 or 11 (section 4.2) may confuse the VIA app. That is the app's business; this implementation depends only on the firmware.
- The interface is not used by the operating system itself (vendor usage page), so no system driver competes for it [ASSUMED].

## 3. Packet format

### 3.1 Request: 32 bytes, host to keyboard

| Byte | Field | Notes |
|---|---|---|
| 0 | Command | One of the commands in section 4. The firmware uses it as an index into a jump table |
| 1–31 | Arguments | Meaning depends on the command. Unused bytes are sent as `00`, except where section 4 says to send `FF` as a marker |

There is no length field, checksum or sequence number.

### 3.2 Reply: 32 bytes, keyboard to host

**The reply is the request buffer itself, sent back after the handler has changed some of its bytes** [CODE; HW for `0x01`]. A byte that the handler does not write returns exactly as it was sent.

Consequences:

- A command that only stores something replies with an exact copy of the request. That copy is **not** an acknowledgement of success: a request that fails a check inside its handler (wrong mode, wrong ID, value out of range, offset out of range) also comes back unchanged. **There is no error reply.**
- For read commands the answer overwrites argument bytes. If the handler ignores the request, the reply still holds what the host put in those bytes. This file therefore sends `FF` in the bytes where an answer is expected when `00` would be a valid answer (sections 4.9 and 4.12). The handlers do not read those bytes [CODE]; the VIA app sends zeros there [ASSUMED]. This marker is a design choice of this file and is untested [VERIFY 7].
- **A command byte without a handler** (0x00, 0x03, 0x04, 0x06, 0x0A, 0x0B, and everything above 0x15) gets the fixed "not implemented" reply: **byte 0 = `01`, byte 2 = `09`**, all other bytes as sent. Standard VIA would answer with `FF` in byte 0; this firmware does not. The reply has the shape of a version reply that says "9".

### 3.3 Checking a reply

Let `req` be the 32 bytes sent and `rep` the report read.

1. `rep` is not exactly 32 bytes → unexpected reply. Stop.
2. `req[0] != 0x01`, `rep[0] == 0x01`, `rep[2] == 0x09`, and all other bytes equal `req` → the firmware has no such command (**unhandled**). Stop. With the allow-list of section 6 this can only happen on a firmware version that is not the expected one.
3. `rep[0] != req[0]` → unexpected reply. Stop.
4. Every byte that the command's handler never writes (the "echo" bytes in the tables of section 4) must equal the request byte → otherwise unexpected reply. Stop.
5. Command-specific checks from section 4: fixed answers (`0x0C`, `0x0D`, `0x11`), the marker bytes (`0x08`, `0x14`), value ranges.

For a command whose reply is a pure echo (`0x05`, `0x07`, `0x09`, `0x0F`, `0x15`) rule 4 means `rep == req`. That proves the packet arrived and the handler returned. Whether the request was carried out is found by reading back (section 5).

### 3.4 Worked examples

The two exchanges that were performed on the keyboard, both with `via_version.py` on 2026-12-03 [HW].

First run, when config byte 49 was `FF` (left there by an older tool's 48-byte config write):

```
written to hidraw (33 bytes)   00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
                               00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
request packet                 01, then 31 × 00
reply (32 bytes read)          01 00 FF, then 29 × 00
```

Second run, after byte 49 had been set to `0B` with a 50-byte config write on the screen interface:

```
request packet                 01, then 31 × 00
reply                          01 00 0B, then 29 × 00
```

Reading the reply: byte 0 is the command, byte 1 is the request's byte 1 untouched, byte 2 is `cfg[49]`. Standard VIA returns a 16-bit version in bytes 1–2, high byte first; `00 0B` read that way is 11, `00 FF` is 255.

A constructed example of the "not implemented" reply (never sent, never to be sent): request `04 00 03 00` + 28 × `00` (standard VIA's "get key code") would come back as `01 00 09 00` + 28 × `00`.

## 4. Commands

Every example below marks its origin: *captured* (sent to the keyboard and its reply recorded [HW]), *reconstructed* (never sent; the reply is what the firmware code would produce from data that was read from the keyboard or from the firmware image), or *constructed* (never sent, made-up data). All reconstructed and constructed bytes were computed with a small model of the handler written from the disassembly, not typed by hand.

In the byte tables, "echo" means the reply byte equals the request byte. Request bytes not listed are `00`; reply bytes not listed are echoes.

### 4.1 Summary

| Cmd | Name here | Request arguments | Reply carries | Changes | Status |
|---|---|---|---|---|---|
| `0x01` | Get protocol version | none | byte 2 = `cfg[49]` | a RAM flag | [HW] |
| `0x02` | Get key matrix state | byte 1 (ignored) | byte 1 = `04`, bytes 2–31 = RAM | clears the two knob bits | [CODE] |
| `0x05` | Set one key code | layer, row, column, code | echo | RAM key map; programs flash | [CODE] |
| `0x07` | Set lighting value | mode-dependent | echo | config RAM copy | [CODE] |
| `0x08` | Get lighting value | mode-dependent | value | nothing | [CODE] |
| `0x09` | Save | none | echo | sets "save in about 3 s" | [CODE] |
| `0x0C` | Macro count | none | byte 1 = `10` | nothing | [CODE] |
| `0x0D` | Macro buffer size | none | bytes 1–2 = `02 00` | nothing | [CODE] |
| `0x0E` | Macro buffer read | offset, size | data from byte 4 | nothing | [CODE] |
| `0x0F` | Macro buffer write | offset, size, data | echo | staging RAM; at offset 0 and 511 also flash | [CODE] |
| `0x10` | Macro reset | none | echo | nothing | [CODE], unused |
| `0x11` | Layer count | none | byte 1 = `04` | nothing | [CODE] |
| `0x12` | Key map read | offset, size | data from byte 4 | nothing | [CODE] |
| `0x13` | (acts as `0x05`) | – | – | as `0x05` | [CODE], **never send** |
| `0x14` | Knob read | layer, direction | code in bytes 4–5 | nothing | [CODE] |
| `0x15` | Knob write | layer, direction, code | echo | RAM key map; programs flash | [CODE] |
| other | – | – | byte 0 = `01`, byte 2 = `09` | nothing | [CODE], **never send** |

Listing addresses in the V0112 image, for whoever checks this against the disassembly: dispatcher 0x2001B638, jump table 0x200208F0 (22 entries), reply code 0x2001B79C, "not implemented" 0x2001BB70. Per-version addresses are in section 10.

### 4.2 `0x01` Get protocol version [HW]

| | Byte | Value |
|---|---|---|
| Request | 0 | `01` |
| | 1–31 | `00` |
| Reply | 0 | `01` |
| | 1 | echo (`00`) |
| | 2 | `cfg[49]` from the RAM copy |
| | 3–31 | echo |

What the keyboard does [CODE]: writes `cfg[49]` into byte 2 and sets a RAM flag that makes the main loop read the VIA endpoint itself from now on (section 2.3). Nothing is stored.

What the answer means [CODE]:

| Reply byte 2 | Lighting commands `0x07` / `0x08` | Knob commands `0x14` / `0x15` | When |
|---|---|---|---|
| `0B` (11) | channel form (section 4.11) | work | factory state of V0111 and V0112 [HW: the development keyboard after its repair] |
| `09` (9) | old value IDs | ignored | after the "VIA V2 V3" key (key code 0x5F8A held 3 s), which also factory-resets key maps, macros and lighting. V0104 always answers 9 |
| anything else | channel form | ignored | not a state the firmware creates. `FF` was seen [HW] after an older tool's 48-byte config write left byte 49 erased. Repair it through the screen interface (`usb-comms.md` section 5.2, "Repairing bytes 48–49") |

Deviation from standard VIA: the version is one byte in byte 2; byte 1 is not written. Since byte 1 is sent as `00`, bytes 1–2 still read as a big-endian 16-bit version.

The reply `01 00 09` is also the "not implemented" pattern (section 3.2). For a `0x01` request it is a real answer.

**V0104**: byte 2 is the constant 9; there is no `cfg[49]` [CODE].

Examples: captured, section 3.4.

### 4.3 `0x02` Get key matrix state [CODE]

| | Byte | Value |
|---|---|---|
| Request | 0 | `02` |
| | 1 | `03` (standard VIA's ID for "switch matrix state"; **the firmware does not read it**) |
| | 2–31 | `00` |
| Reply | 0 | `02` |
| | 1 | `04`, whatever was sent |
| | 2 + 2r | row r (0–7), columns 8–14: bit (c − 8) is 1 while the key at (r, c) is down |
| | 3 + 2r | row r, columns 0–7: bit c |
| | 18–31 | 14 further RAM bytes. No code was found that writes them; ignore them |

What the keyboard does: copies 30 bytes of RAM into reply bytes 2–31. The first 16 are the committed (debounced) key state that the key scan keeps, two bytes per row. No value other than the matrix state is available: standard VIA's uptime, layout options and firmware version requests all get this same reply.

Positions of interest (section 4.4): the knob's two virtual keys are row 7, columns 0 and 1, so **reply byte 17, bit 0 = one anticlockwise step, bit 1 = one clockwise step**. The knob decoder sets the bit; this handler clears both bits after a reply has carried them, so each step shows in one reply only. The slide switch is row 6, column 14: reply byte 14, bit 6 [ASSUMED: it is scanned as a matrix position; which switch position reads as 1 is not known].

The bit order inside the two bytes is read from the scan code (the high and the low byte of a 16-bit column mask) and has not been seen on hardware [VERIFY 8].

Changes nothing that is stored. Polling it is harmless apart from the traffic.

**V0104**: reply byte 1 is `03`; the rest is the same code [CODE].

Examples (reconstructed; no key held, then A held, then Enter held, then one clockwise knob step):

```
request  02 03, then 30 × 00
reply    02 04, then 30 × 00
reply    02 04 00 00 00 00 00 00 00 02, then 22 × 00                           A = (3,1): byte 9, bit 1
reply    02 04 00 00 00 00 00 00 20, then 23 × 00                              Enter = (3,13): byte 8, bit 5
reply    02 04 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 02, then 14 × 00   (7,1): byte 17, bit 1
```

### 4.4 The key map: indices and key codes

**Layout** [CODE]. The firmware keeps 4 layers. Each layer is 120 key codes of 16 bits, stored high byte first, in the order of the **matrix index**:

```
index  = row × 15 + column              row 0–7, column 0–14, index 0–119
global = layer × 120 + index            layer 0–3, global 0–479
offset = 2 × global                     byte offset in the 960-byte key map, 0–958
```

This is VIA's 8 × 15 matrix. Only part of it is real:

| Rows | Content |
|---|---|
| 0–5 | the keys (6 scanned rows × 15 columns) |
| 6 | only column 14 exists: the Win/Mac slide switch, read as a key |
| 7 | only columns 0 and 1 exist: the knob's two virtual keys |

Layer use: layer 0 is the base layer; layer 1 is active while Fn is held; layers 2 and 3 are copies of layer 0 at the factory and are reached only through layer key codes.

Factory layer 0, as stored in the V0112 and V0111 images [CODE]. Each cell is the 16-bit code; `(n)` marks the positions explained below:

| row \ col | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | 0029 Esc | 003A F1 | 003B | 003C | 003D | 003E | 003F | 0040 | 0041 | 0042 | 0043 | 0044 | 0045 F12 | 0046 PrtSc | 00A8 (1) |
| 1 | 0035 ` | 001E 1 | 001F | 0020 | 0021 | 0022 | 0023 | 0024 | 0025 | 0026 | 0027 0 | 002D - | 002E = | 002A Bksp | 0049 Ins |
| 2 | 002B Tab | 0014 Q | 001A W | 0008 E | 0015 R | 0017 T | 001C Y | 0018 U | 000C I | 0012 O | 0013 P | 002F [ | 0030 ] | 0031 \ | 004C Del |
| 3 | 0039 Caps | 0004 A | 0016 S | 0007 D | 0009 F | 000A G | 000B H | 000D J | 000E K | 000F L | 0033 ; | 0034 ' | 0032 (2) | 0028 Enter | 004B PgUp |
| 4 | 00E1 LShift | 0064 (2) | 001D Z | 001B X | 0006 C | 0019 V | 0005 B | 0011 N | 0010 M | 0036 , | 0037 . | 0038 / | 0087 (2) | 00E5 RShift | 0052 Up |
| 5 | 00E0 LCtrl | 00E3 LWin | 00E2 LAlt | 0000 (2) | 004A Home | 004D End | 004E PgDn | 004F Right | 002C Space | 00E6 RAlt | (3) Fn | 0065 Menu | 00E4 RCtrl | 0050 Left | 0051 Down |
| 6 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 5F8B (4) |
| 7 | 00AA (5) | 00A9 (5) | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 | 0000 |

1. Index 14, (0,14): mute. Probably the knob's push switch [ASSUMED: the position has no LED].
2. (3,12), (4,1), (4,12), (5,3): probably no switch on this board [ASSUMED].
3. Index 85, (5,10): the Fn key. The image stores 0x5F10; at start-up the firmware replaces it, on layers 0 and 1, with 0x5221 (or 0x5101 when `cfg[49]` is 9). All three mean "layer 1 while held".
4. Index 104, (6,14): the slide switch, code 0x5F8B on all four layers. **Not a key. Leave it alone.**
5. Index 105, (7,0): knob anticlockwise, volume down. Index 106, (7,1): knob clockwise, volume up.

Factory layer 1 (Fn) is layer 0 with these changes [CODE]. The firmware writes the 23 special codes at start-up from one of two tables, chosen by `cfg[49]` at that moment, before the layers are first stored. Which set a given keyboard holds depends on `cfg[49]` at its last factory reset; both sets act the same.

| Index | (row, col) | Key | Code when `cfg[49]` = 9 | Code otherwise | Action with Fn |
|---|---|---|---|---|---|
| 1–12 | (0,1)–(0,12) | F1–F12 | 00AF 00AA 00A9 00A8 00AD 00AC 00AE 00AB 00B1 00B5 00B2 00B4 | same | media select, volume down, volume up, mute, stop, previous, play/pause, next, mail, browser home, calculator, browser search |
| 26 | (1,11) | - | 5CCC | 782A | backlight slower |
| 27 | (1,12) | = | 5CCB | 7829 | backlight faster |
| 28 | (1,13) | Backspace | 5CC2 | 7820 | backlight on / off |
| 31 | (2,1) | Q | 5F81 | 7F01 | Bluetooth 1 |
| 32 | (2,2) | W | 5F82 | 7F02 | Bluetooth 2 |
| 33 | (2,3) | E | 5F83 | 7F03 | Bluetooth 3 |
| 34 | (2,4) | R | 5F80 | 7F00 | 2.4G mode |
| 41 | (2,11) | [ | 5CC8 | 7826 | saturation down |
| 42 | (2,12) | ] | 5CC7 | 7825 | saturation up |
| 43 | (2,13) | \ | 5CC3 | 7821 | next effect |
| 51 | (3,6) | H | 5F88 | 7F08 | key scan mode |
| 58 | (3,13) | Enter | 5F87 | 7F07 | screen mode |
| 59 | (3,14) | PgUp | 5F85 | 7F05 | LED indicator mode |
| 63 | (4,3) | X | 5F89 | 7F09 | screen on / off |
| 73 | (4,13) | Right Shift | 5F8A | 7F0A | **hold 3 s: VIA mode switch and factory reset** |
| 74 | (4,14) | Up | 5CC9 | 7827 | brightness up |
| 76 | (5,1) | Left Win | 5F84 | 7F04 | Win-key lock |
| 81 | (5,6) | PgDn | 5F86 | 7F06 | LED indicator colour |
| 82 | (5,7) | Right | 5CC5 | 7823 | colour forward |
| 83 | (5,8) | Space | 5C00 | 7C00 | **hold 3 s: factory reset** |
| 85 | (5,10) | Fn | 5101 | 5221 | layer 1 while held (also on layer 0) |
| 88 | (5,13) | Left | 5CC6 | 7824 | colour back |
| 89 | (5,14) | Down | 5CCA | 7828 | brightness down |

**Key codes the firmware acts on** [CODE]. It tests every key code against both numberings at all times: the older one (what VIA uses for protocol 9 and 10) and VIA's protocol-11 one. `cfg[49]` does not change this. Any code outside this table sends an empty key report: the key does nothing.

| Kind | Older numbering | Protocol-11 numbering | Notes |
|---|---|---|---|
| No key | 0x0000 | same | |
| Ordinary keys | 0x0004–0x0091 | same | HID usage number |
| Modifiers | 0x00E0–0x00E7 | same | LCtrl, LShift, LAlt, LWin, RCtrl, RShift, RAlt, RWin |
| System power, sleep, wake | 0x00A5–0x00A7 | same | |
| Media keys | 0x00A8–0x00BE | same | 0x00A8 mute, 0x00A9 volume up, 0x00AA volume down |
| Mouse keys | 0x00F0–0x00FC | 0x00CD–0x00D5, 0x00D9–0x00DC | |
| Shift + key | 0x021E–0x0238 | same | no other modifier combination is handled |
| Layer 1 / layer 2 while held (Fn) | 0x5F10, 0x5F11 | – | VIA's protocol-11 numbers 0x7700, 0x7701 are accepted and **do nothing** |
| Layer n while held, Space when tapped | 0x412C, 0x422C, 0x432C | same | n = 1–3 |
| Go to layer n (TO) | 0x5010–0x5017 | 0x5200–0x5209 | |
| Layer n while held (MO) | 0x5100–0x5107 | 0x5220–0x5229 | |
| Toggle layer n (TG) | 0x5300–0x5307 | 0x5260–0x5269 | |
| Layer n for the next key (OSL) | 0x5400–0x5407 | 0x5280–0x5289 | |
| Tap-toggle (TT) | 0x5800–0x5807 | 0x52C0–0x52C9 | accepted, does nothing |
| Reset | 0x5C00 | 0x7C00 | **held 3 s together with Fn: factory reset of all settings.** Not a bootloader jump |
| N-key rollover on / off | 0x5C14 | 0x7C13 | VIA's own protocol-11 number 0x7013 does nothing |
| Grave / Escape | 0x5C16 | 0x7C16 | |
| Backlight on / off | 0x5CC2 | 0x7820 | |
| Effect next / previous | 0x5CC3, 0x5CC4 | 0x7821, 0x7822 | |
| Colour forward / back | 0x5CC5, 0x5CC6 | 0x7823, 0x7824 | |
| Saturation up / down | 0x5CC7, 0x5CC8 | 0x7825, 0x7826 | |
| Brightness up / down | 0x5CC9, 0x5CCA | 0x7827, 0x7828 | |
| Speed up / down | 0x5CCB, 0x5CCC | 0x7829, 0x782A | |
| Effect 6, 5, 1, 4, 11, 10, 12, 15 directly | 0x5CCD–0x5CD4 | 0x782B–0x7832 | |
| Shift / Ctrl / Alt that type a bracket when tapped, Shift-Enter | 0x5CD7–0x5CD9, 0x5CF3–0x5CF6 | 0x7C18–0x7C1E | |
| Macro 0–15 | 0x5F12–0x5F21 | 0x7702–0x7711 | section 4.15 |
| Vendor codes | 0x5F80–0x5F8C | 0x7F00–0x7F0C | next table |

Vendor codes in V0111 and V0112 [CODE]. Names are the vendor's, from its VIA definition file. **V0104 numbers them differently from 0x5F85 on** (section 10.3).

| Code (protocol 11) | Vendor name | What it does | Hazard |
|---|---|---|---|
| 0x5F80 (0x7F00) | 2.4G MODE | Held 3 s with Fn, in 2.4G mode: starts pairing and restarts the keyboard | restart |
| 0x5F81–0x5F83 (0x7F01–0x7F03) | Bluetooth 1–3 | In Bluetooth mode: selects the device and restarts; held 3 s with Fn: pairing | restart |
| 0x5F84 (0x7F04) | LOCK WIN KEY | Toggles `cfg[21]` | – |
| 0x5F85 (0x7F05) | LED LOGO MODE | Steps `cfg[28]` | – |
| 0x5F86 (0x7F06) | LED LOGO COLOUR | Steps `cfg[32]` / `cfg[31]` | – |
| 0x5F87 (0x7F07) | OLED SET DOWN | Steps `cfg[33]` (what the screen shows) | – |
| 0x5F88 (0x7F08) | KEY SCAN DELAY | Toggles `cfg[48]` (key scan mode) and releases all keys | changes typing behaviour |
| 0x5F89 (0x7F09) | OLED POWER SET | Screen drawing on / off until the next restart | – |
| **0x5F8A (0x7F0A)** | VIA V2 V3 | **Held 3 s, with or without Fn: flips `cfg[49]` between 11 and 9 and factory-resets key maps, macros and lighting** | **destructive** |
| 0x5F8B (0x7F0B) | (none) | The slide switch's code: sets `cfg[27]` (Mac layout) while the contact is closed, clears it on release | belongs on index 104 only |
| 0x5F8C (0x7F0C) | (none) | Sends Win + C, or Win + Space in Mac layout | – |
| 0x5F8D–0x5F95 (0x7F0D–0x7F15) | (none) | Do nothing on a key in V0111 and V0112: the key processing does not pass them on | – |

What a factory reset keeps [CODE]: config bytes 27, 33–41, 43, 44, 46 and 49. Key maps, macros and all other settings return to the factory values.

### 4.5 `0x11` Layer count [CODE]

| | Byte | Value |
|---|---|---|
| Request | 0 | `11` |
| Reply | 0 | `11` |
| | 1 | `04` |

A constant. Changes nothing. Same in V0104.

Example (reconstructed): request `11`, then 31 × `00`; reply `11 04`, then 30 × `00`.

### 4.6 `0x12` Key map read [CODE]

| | Byte | Value |
|---|---|---|
| Request | 0 | `12` |
| | 1–2 | byte offset into the 960-byte key map, big-endian, 0–958 |
| | 3 | size in bytes, 1–28 |
| | 4–31 | `00` |
| Reply | 0–3 | echo |
| | 4 … 3 + size | key map bytes: 16-bit codes, high byte first |
| | 4 + size … 31 | echo (`00`) |

What the keyboard does: the offset selects the layer (0–239 layer 0, 240–479 layer 1, 480–719 layer 2, 720–959 layer 3). It reads `size` bytes from that layer's **newest flash record**, starting at (offset − 240 × layer), into the packet from byte 4. It reads the flash, not the RAM array; the two agree because every key map write changes both. Changes nothing.

Deviations from standard VIA, each a hazard the host must avoid:

- **The size is not limited.** A size above 28 writes past the end of the 32-byte packet buffer, into the RAM that follows it: the key matrix state, then the macro staging buffer. Never send a size above 28.
- **A read does not continue into the next layer.** A read that starts in one layer and runs past its 240th byte returns whatever follows that layer's record in its flash sector (erased flash, as a rule). Split reads at multiples of 240.
- An offset above 959 returns the packet unchanged.
- Size 0 reads nothing. Not used.

Host rules: `size` 1–28 and even; `offset` even; `(offset mod 240) + size <= 240`. The standard plan for a whole layer L is 9 requests: offsets 240 × L + 0, 28, 56, … 196 with size 28, then 240 × L + 224 with size 16.

Same code in V0104.

Examples (reconstructed from the factory key maps in the V0112 image, built with `cfg[49]` = 11; a keyboard whose key map was changed returns its own data):

```
layer 0, keys 0–13     request  12 00 00 1C, then 28 × 00
                       reply    12 00 00 1C 00 29 00 3A 00 3B 00 3C 00 3D 00 3E 00 3F 00 40 00 41 00 42 00 43 00 44 00 45 00 46
layer 0, keys 98–111   request  12 00 C4 1C, then 28 × 00
                       reply    12 00 C4 1C 00 00 00 00 00 00 00 00 00 00 00 00 5F 8B 00 AA 00 A9, then 10 × 00
layer 0, keys 112–119  request  12 00 E0 10, then 28 × 00
                       reply    12 00 E0 10, then 28 × 00
layer 1, keys 28–41    request  12 01 28 1C, then 28 × 00
                       reply    12 01 28 1C 78 20 00 49 00 2B 7F 01 7F 02 7F 03 7F 00 00 17 00 1C 00 18 00 0C 00 12 00 13 78 26
layer 3, keys 112–119  request  12 03 B0 10, then 28 × 00
                       reply    12 03 B0 10, then 28 × 00
```

In the second example the slide switch (index 104) and the two knob codes (105, 106) are visible.

### 4.7 `0x05` Set one key code [CODE]

| | Byte | Value |
|---|---|---|
| Request | 0 | `05` |
| | 1 | layer, 0–3 |
| | 2 | row, 0–7 |
| | 3 | column, 0–14 |
| | 4 | key code, high byte |
| | 5 | key code, low byte |
| | 6–31 | `00` |
| Reply | 0–31 | echo |

What the keyboard does, in this order:

1. Computes `t = 2 × (layer × 120 + row × 15 + column)`. If `t > 959` the packet returns unchanged and nothing happens.
2. Picks the layer from `t` (`t / 240`), not from byte 1, and the position inside the layer as `((row × 15 + column) & 127) × 2`.
3. Stores bytes 4 and 5 at that position of the layer's RAM array. **The key acts with its new code at once.**
4. Advances the layer's flash log by 240 bytes. If the new position is above 3600 it erases the layer's 4 KB sector and starts again at 0.
5. Programs the whole 240-byte layer from RAM at the new position.
6. Replies.

So each `0x05` is saved immediately; no save command is involved. Every call costs one 240-byte flash program, and every 16th call on the same layer costs a sector erase.

Hazards:

- **Row and column are not checked one by one.** With a row above 7 or a column above 14, steps 1 and 2 disagree: the code lands in another layer's RAM array, or behind the last array, and the layer chosen by `t` is programmed to flash. For example layer 0, row 8, column 0 writes over the first key of layer 2 in RAM and then programs layer 1. The host must enforce layer 0–3, row 0–7, column 0–14.
- **The reply does not confirm anything** (section 3.3). Read the key back with `0x12`.
- **Never store 0xFFFF.** At start-up the firmware finds the newest record of each log by looking for the first slot whose first four bytes are all `FF` [CODE: the log search, called for every log]. A layer whose first two keys are both 0xFFFF would look like an empty slot.
- The code is stored whatever it is. Section 6 lists the codes that need the user's confirmation.

Same layout as standard VIA. Same code in V0104.

Example (constructed): make Caps Lock, index 45 = (3,0) on layer 0, a Left Ctrl (0x00E0), then read it back at byte offset 90.

```
request  05 00 03 00 00 E0, then 26 × 00
reply    05 00 03 00 00 E0, then 26 × 00
request  12 00 5A 02, then 28 × 00
reply    12 00 5A 02 00 E0, then 26 × 00
```

### 4.8 `0x13`: handled, never to be sent [CODE]

In standard VIA `0x13` writes a block of the key map: bytes 1–2 offset, byte 3 size, data from byte 4. **In this firmware the handler is a copy of the `0x05` code**: it reads byte 1 as layer, byte 2 as row, byte 3 as column and bytes 4–5 as one key code.

A standard block write is therefore misread. `13 00 00 1C` + 28 data bytes (offset 0, size 28) would be taken as layer 0, row 0, column 28 and would store the first two data bytes at key index 28 of layer 0. An implementation must not contain this command. To write several keys, send one `0x05` per key.

**V0104**: `0x13` is not handled at all (fixed "not implemented" reply).

### 4.9 `0x14` Knob read [CODE]

Works only while `cfg[49]` is exactly 11.

| | Byte | Value |
|---|---|---|
| Request | 0 | `14` |
| | 1 | layer, 0–3 |
| | 2 | `00` (standard VIA's encoder number; **not read**) |
| | 3 | direction: `00` anticlockwise, `01` clockwise (any non-zero value counts as clockwise) |
| | 4–5 | `FF FF` (marker, section 3.2) |
| | 6–31 | `00` |
| Reply | 0–3 | echo |
| | 4–5 | key code, high byte first |
| | 6–31 | echo |

What the keyboard does: reads 2 bytes from the layer's newest flash record at byte offset 210 (anticlockwise, key index 105) or 212 (clockwise, key index 106). These are the key map entries (7,0) and (7,1); the same bytes are returned by `0x12`. Changes nothing.

- `cfg[49]` not 11: the packet returns unchanged, so bytes 4–5 are still `FF FF`. Treat `FF FF` as "not answered".
- A layer value other than 1, 2 or 3 reads layer 0. The host must keep it 0–3.

**V0104**: not handled (fixed "not implemented" reply).

Examples (reconstructed from the factory key map):

```
layer 0, anticlockwise   request  14 00 00 00 FF FF, then 26 × 00     reply  14 00 00 00 00 AA, then 26 × 00
layer 0, clockwise       request  14 00 00 01 FF FF, then 26 × 00     reply  14 00 00 01 00 A9, then 26 × 00
cfg[49] = 9              request  14 00 00 00 FF FF, then 26 × 00     reply  14 00 00 00 FF FF, then 26 × 00
```

### 4.10 `0x15` Knob write [CODE]

Works only while `cfg[49]` is exactly 11.

| | Byte | Value |
|---|---|---|
| Request | 0 | `15` |
| | 1 | layer, 0–3 |
| | 2 | `00` (not read) |
| | 3 | direction: `00` anticlockwise, `01` clockwise |
| | 4–5 | key code, high byte first |
| | 6–31 | `00` |
| Reply | 0–31 | echo |

What the keyboard does: stores the code in the layer's RAM array at byte offset 210 or 212 and then appends the layer to its flash log exactly as `0x05` does (steps 4–6 of section 4.7). It is the same as `0x05` with row 7 and column 0 or 1. A layer above 3 is ignored (packet unchanged). With `cfg[49]` not 11 the packet returns unchanged and nothing is stored.

Because `0x05` and `0x12` reach the same two entries in every mode and in every firmware version, section 5.9 uses them and keeps `0x14` / `0x15` as an alternative.

**V0104**: not handled.

Example (constructed): put volume up (0x00A9) on clockwise, layer 0. Request and reply: `15 00 00 01 00 A9`, then 26 × `00`.

### 4.11 The lighting values

VIA reaches four values of the backlight. How a packet names them depends on the mode (section 4.2) [CODE]:

- **Channel form**, used when `cfg[49]` is anything but 9: byte 1 is the channel and must be `03` (standard VIA's RGB-matrix channel), byte 2 is the value ID `01`–`04`, data starts at byte 3.
- **Old form**, used when `cfg[49]` is 9: byte 1 is the value ID `80`–`83` (standard VIA's old RGB-light IDs), data starts at byte 2.

The two sets of IDs do not overlap. A request in the wrong form fails every check and comes back unchanged; it cannot change the wrong value.

| Value | Channel form | Old form | Config byte |
|---|---|---|---|
| Brightness | ID `01`. One byte: the level 0–9. Set: a value above 8 is stored as 9 | ID `80`. One byte, 0–72. Set: 0 → level 0; 1–8 → 1; 9–16 → 2; … 65–72 → 9; **above 72 ignored**. Get: level × 8 | 2 |
| Effect | ID `02`. One byte, 0–18. Set: a value above 18 is stored as 1 | ID `81`. Same | 1 |
| Speed | ID `03`. One byte `v`, 0–4, **4 = fastest**. Set: `cfg[3] = 4 − v`, no range check. Get: `4 − cfg[3]` | ID `82`. One byte `v`, 0–3. Set: `cfg[3] = 3 − v`, no range check. Get: `4 − cfg[3]`, except 3 when `cfg[3]` is 0 | 3 |
| Colour | ID `04`. Two bytes: colour index, saturation | ID `83`. Same two bytes | 9, 6–8, 47 |

The ranges are the vendor's own (its VIA definition file gives 0–9, 0–18 and 0–4 for the channel form). They are not QMK's 0–255 ranges.

**Brightness** levels map to a light level through the table `00 08 10 18 20 28 30 38 40 48` (level × 8) [CODE]. In the old form, send `8 × level` to set a level and divide the reply by 8 to read it.

**Effect** numbers (`cfg[1]`), names from the vendor's files [CODE]:

| | | | |
|---|---|---|---|
| 0 off | 5 breathe | 10 starry | 15 rain |
| 1 wave | 6 light | 11 flowers open | 16 scan |
| 2 colour cloud | 7 slowly off | 12 traverse | 17 trigger colour |
| 3 vortex | 8 stone | 13 wave bar | 18 centre spread |
| 4 mix colour | 9 laser | 14 meteor | |

**Speed.** The record holds 0 (fastest) to 4 (slowest). The two forms convert differently, and the old form does not round-trip:

| Record value `cfg[3]` | Channel form: send / read | Old form: send | Old form: read |
|---|---|---|---|
| 0 (fastest) | 4 | 3 | 3 |
| 1 | 3 | 2 | 3 |
| 2 | 2 | 1 | 2 |
| 3 | 1 | 0 | 1 |
| 4 (slowest) | 0 | cannot be set (it would need −1) | 0 |

In the old form a reply of 3 means record value 0 or 1. Send only the values in the table: the firmware would store anything, and `cfg[3]` outside 0–4 is not a state the keyboard's own keys can produce.

**Colour.** Both forms run the same code [CODE]:

```
cfg[9]    = index                       (stored unchanged)
cfg[6..8] = palette[index]              (3 bytes: red, green, blue)
cfg[47]   = 255 − saturation
```

The palette is the 9-entry table of the LED indicator colours:

| Index | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 |
|---|---|---|---|---|---|---|---|---|---|
| Name | red | orange | yellow | green | teal | blue | purple | white | black |
| R G B | `FF 00 00` | `FF 60 00` | `FF FF 00` | `00 FF 00` | `00 FF FF` | `00 00 FF` | `80 00 FF` | `FF FF FF` | `00 00 00` |

This is the odd part. Standard VIA sends a hue of 0–255 in this byte. **The firmware uses the byte as a row number in the palette, with no scaling and no limit.** Index 9 and above reads 3 unrelated bytes that follow the palette in the image (rows 9–11 are `00 00 A0`, `FF 00 00`, `FF FF FF`; the rest was not examined). **Send only 0–8.**

More to know about the colour value:

- The command does not touch `cfg[5]`. While `cfg[5]` is `FF` (rainbow, the factory setting) the single colour in bytes 6–8 is not what the effects show. Switching to single colour needs the keyboard's colour key or a screen-interface config write.
- The keyboard's own colour key uses `cfg[9]` differently: as a position 0–45 on a 46-step colour wheel, with its own table for bytes 6–8 (below). After a VIA colour set, `cfg[9]` holds a palette index; after a key press it holds a wheel position. **A get returns `cfg[9]` either way and cannot say which it is.** The actual colour is in bytes 6–8, which only the screen interface can read (section 5.11).
- The colour key also updates some live colour variables that this command does not. Whether a VIA colour change shows on the keys at once is not determined [VERIFY 9].
- Saturation is 0 (white) to 255 (full colour). The keyboard's saturation keys move `cfg[47]` in steps of 15.

The colour wheel of the keyboard's own colour key [CODE; positions 16, 42 and 45 were seen on the keyboard, HW]. `hue` is the nearest standard-VIA hue (0–255) of each position; the steps are uneven, so any conversion between a hue and a position has to go through this table. VIA never uses this table; it is here to interpret a `cfg[9]` that the keys set.

```
pos  hue  R  G  B      pos  hue  R  G  B      pos  hue  R  G  B
 0    0  FF 01 00     16   90  00 FF 1A     32  179  32 00 FF
 1    4  FF 1A 00     17   94  00 FF 32     33  187  63 00 FF
 2    8  FF 32 00     18  104  00 FF 6D     34  196  98 00 FF
 3   18  FF 6D 00     19  111  00 FF 98     35  204  C8 00 FF
 4   20  FF 77 00     20  119  00 FF C8     36  213  FF 00 FF
 5   38  FF E3 00     21  128  00 FF FF     37  215  FF 00 F8
 6   43  FF FF 00     22  129  00 F8 FF     38  217  FF 00 EA
 7   44  F8 FF 00     23  134  00 DC FF     39  219  FF 00 DC
 8   49  DC FF 00     24  136  00 CE FF     40  222  FF 00 CE
 9   51  CE FF 00     25  144  00 9E FF     41  230  FF 00 9E
10   59  9E FF 00     26  152  00 72 FF     42  239  FF 00 68
11   68  68 FF 00     27  159  00 45 FF     43  242  FF 00 55
12   76  35 FF 00     28  166  00 1D FF     44  247  FF 00 35
13   81  18 FF 00     29  171  00 00 FF     45  252  FF 00 18
14   85  00 FF 00     30  171  01 00 FF
15   86  00 FF 01     31  175  1A 00 FF
```

Not reachable through VIA at all: the backlight switch (`cfg[45]`), the colour mode (`cfg[5]`), the direction (`cfg[4]`), the LED indicator (`cfg[28]`, `29`, `31`, `32`), the screen and the clock. Standard VIA's old backlight IDs `09` and `0A` are not handled.

### 4.12 `0x08` Get lighting value [CODE]

Channel form (`cfg[49]` ≠ 9):

| | Byte | Value |
|---|---|---|
| Request | 0 | `08` |
| | 1 | `03` |
| | 2 | value ID: `01` brightness, `02` effect, `03` speed, `04` colour |
| | 3–4 | `FF FF` (marker, section 3.2) |
| | 5–31 | `00` |
| Reply | 0–2 | echo |
| | 3 | ID 1: `cfg[2]`. ID 2: `cfg[1]`. ID 3: `4 − cfg[3]`. ID 4: `cfg[9]` |
| | 4 | IDs 1–3: `00`. ID 4: `255 − cfg[47]` (saturation) |
| | 5–31 | echo |

Old form (`cfg[49]` = 9):

| | Byte | Value |
|---|---|---|
| Request | 0 | `08` |
| | 1 | value ID: `80` brightness, `81` effect, `82` speed, `83` colour |
| | 2–3 | `FF FF` (marker) |
| | 4–31 | `00` |
| Reply | 0–1 | echo |
| | 2 | ID 80: `cfg[2] × 8`. ID 81: `cfg[1]`. ID 82: `4 − cfg[3]`, or 3 when `cfg[3]` is 0. ID 83: `cfg[9]` |
| | 3 | IDs 80–82: `00`. ID 83: `255 − cfg[47]` |
| | 4–31 | echo |

What the keyboard does: reads the **RAM copy** of the config record, so the answer includes changes that are not saved yet. Changes nothing.

Not answered (packet returns unchanged, the two marker bytes still `FF FF`): channel other than 3, an unknown ID, or a request in the wrong form for the current mode. Check: for brightness, effect and speed the second marker byte must have become `00`; for colour the pair must not be `FF FF`.

Valid answers: brightness 0–9 (old form 0–72, a multiple of 8), effect 0–18, speed 0–4, colour index 0–8 if VIA set it and 0–45 if the keys did.

**V0104**: the handler does not read the config at all. It returns constants: brightness `FF 00`, effect `12 00`, speed `02 00`, colour `AA EF`. Do not use `0x08` on V0104 (section 10).

Examples (reconstructed from the config record read from the development keyboard on 2026-12-03 18:59 through the screen interface: `cfg[1]` = `11`, `cfg[2]` = `08`, `cfg[3]` = `00`, `cfg[9]` = `2A`, `cfg[47]` = `1E`; assuming the RAM copy still equals it):

```
channel form (cfg[49] = 0B, the keyboard's state)
brightness   request  08 03 01 FF FF, then 27 × 00     reply  08 03 01 08 00, then 27 × 00
effect       request  08 03 02 FF FF, then 27 × 00     reply  08 03 02 11 00, then 27 × 00
speed        request  08 03 03 FF FF, then 27 × 00     reply  08 03 03 04 00, then 27 × 00
colour       request  08 03 04 FF FF, then 27 × 00     reply  08 03 04 2A E1, then 27 × 00
wrong form   request  08 80 FF FF, then 28 × 00        reply  08 80 FF FF, then 28 × 00

old form (what the same record would give if cfg[49] were 09)
brightness   request  08 80 FF FF, then 28 × 00        reply  08 80 40 00, then 28 × 00
effect       request  08 81 FF FF, then 28 × 00        reply  08 81 11 00, then 28 × 00
speed        request  08 82 FF FF, then 28 × 00        reply  08 82 03 00, then 28 × 00
colour       request  08 83 FF FF, then 28 × 00        reply  08 83 2A E1, then 28 × 00
wrong form   request  08 03 01 FF FF, then 27 × 00     reply  08 03 01 FF FF, then 27 × 00
```

The colour answer `2A` = 42 is a wheel position set with the keyboard's keys (pink, `FF 00 68`), not a palette index.

### 4.13 `0x07` Set lighting value [CODE]

Channel form (`cfg[49]` ≠ 9):

| | Byte | Value |
|---|---|---|
| Request | 0 | `07` |
| | 1 | `03` |
| | 2 | value ID `01`–`04` |
| | 3 | ID 1: level 0–9. ID 2: effect 0–18. ID 3: speed 0–4 (4 = fastest). ID 4: palette index 0–8 |
| | 4 | ID 4: saturation 0–255. Otherwise `00` |
| | 5–31 | `00` |
| Reply | 0–31 | echo. One exception: for ID 1 the firmware replaces a level above 8 by `09` in the packet before storing it, so byte 3 comes back as `09` |

Old form (`cfg[49]` = 9):

| | Byte | Value |
|---|---|---|
| Request | 0 | `07` |
| | 1 | value ID `80`–`83` |
| | 2 | ID 80: `8 × level` (0, 8, … 72). ID 81: effect 0–18. ID 82: speed 0–3 (table in 4.11). ID 83: palette index 0–8 |
| | 3 | ID 83: saturation 0–255. Otherwise `00` |
| | 4–31 | `00` |
| Reply | 0–31 | echo |

What the keyboard does: changes bytes of the **RAM copy** of the config record as described in section 4.11. Nothing is written to flash.

- Brightness and speed are read by the lighting code on every pass, so they act at once [CODE: the readers; not watched on hardware] [VERIFY 9].
- Effect: if the value differs from the old one the firmware restarts the lighting effect, as its own effect key does.
- Colour: section 4.11.
- **The value is not saved.** It is lost at the next restart unless the record is saved: by `0x09` (section 4.14), or as a side effect of any save the keyboard does on its own (a brightness or speed key released, Fn released after a settings key). A save writes all 64 RAM bytes.
- A screen-interface config write before the save discards the value (section 1.3).

Not carried out (packet returns unchanged): channel other than 3, unknown ID, wrong form for the mode, old-form brightness above 72. Out-of-range values that *are* stored: effect above 18 (as 1), channel-form brightness above 8 (as 9), any speed, any colour index. The host enforces the ranges in the tables.

The reply never tells whether the value was stored. Read it back with `0x08`.

**V0104**: only the old form exists. **Every `0x07` packet, whatever its ID, makes the keyboard save the config record to flash at once.** ID `83` stores nothing and overwrites reply bytes 2–3 with `AA EF` (section 10).

Examples (constructed):

```
channel form
brightness 5              07 03 01 05, then 28 × 00        reply identical         cfg[2] = 5
brightness 200            07 03 01 C8, then 28 × 00        reply 07 03 01 09 …     cfg[2] = 9   (do not send)
effect 4                  07 03 02 04, then 28 × 00        reply identical         cfg[1] = 4, effect restarts
speed 3 (record value 1)  07 03 03 03, then 28 × 00        reply identical         cfg[3] = 1
blue, full saturation     07 03 04 05 FF, then 27 × 00     reply identical         cfg[9] = 05, cfg[6..8] = 00 00 FF, cfg[47] = 00

old form
level 5                   07 80 28, then 29 × 00           reply identical         cfg[2] = 5
effect 4                  07 81 04, then 29 × 00           reply identical         cfg[1] = 4
record speed 1            07 82 02, then 29 × 00           reply identical         cfg[3] = 1
blue, full saturation     07 83 05 FF, then 28 × 00        reply identical         as above
```

### 4.14 `0x09` Save [CODE]

| | Byte | Value |
|---|---|---|
| Request | 0 | `09` |
| | 1–31 | `00` (byte 1 is standard VIA's channel; **not read**) |
| Reply | 0–31 | echo |

What the keyboard does: sets a "save requested" flag and zeroes a counter. A timer routine counts that counter to 60, one count per 50 timer ticks, so **about 3 seconds later** (tick length 1 ms inferred) it turns the flag into the firmware's ordinary "save the config record" request, and the main loop then appends the 64-byte RAM copy to the record log at 0x83000 [CODE] [VERIFY 6].

- The reply comes at once and says nothing about the save. No report is sent when the save happens.
- Every `0x09` restarts the 3 seconds. The counter is shared with the key-hold timer, so some key presses restart it too.
- If the keyboard loses power or restarts within those seconds, nothing was saved.
- The whole RAM record is saved: the VIA lighting values and anything else in the RAM copy.
- Each save uses one of the 60 record slots of the log sector; the 61st erases the sector. Save once per user action, not once per changed value.

`0x09` has nothing to do with the key map, the knob or the macros: those are written to flash by their own commands.

**V0104**: not handled (fixed "not implemented" reply). Not needed there: `0x07` saves by itself.

Example (constructed): request and reply `09`, then 31 × `00`.

### 4.15 The macro buffer

One buffer of **512 bytes** holds all **16 macros** [CODE]. Macro n (0–15) is played by key code 0x5F12 + n (0x7702 + n in the protocol-11 numbering).

What is known about the content, from a first reading of the macro player in V0112 (same code in V0111) [CODE] [VERIFY 10]:

- The macros follow each other, each ended by a `00` byte. Macro n is the n-th such sequence. Unused space is `00`.
- A byte other than the ones below is a character to type. The player converts `a`–`z`, `A`–`Z` (with Shift), `0`–`9` and the space. For any other character it produces key code 0 in this reading, so punctuation typed as plain text probably does not work.
- `01` is a prefix for an action: `01 01 kk` taps key code `kk`; `01 02 kk` presses it; `01 03 kk` releases it; `01 04` + decimal digits in ASCII + `7C` (`|`) is a delay (unit not traced; standard VIA means milliseconds). `kk` is an 8-bit HID usage; `E0`–`E7` are the modifiers.
- A byte `FF` has its own branch in the player; what it is for was not worked out.

This matches standard VIA's protocol-11 macro encoding as far as it was read. The player never reads `cfg[49]` [CODE], so the encoding is the same in both modes.

Storage [CODE]: `0x0F` fills a 512-byte **staging buffer** in RAM and programs it into flash on a commit. The flash holds a log of 512-byte records in sector 0x8A000 (record positions 0, 512, … 3072; then the sector is erased). `0x0E` reads the newest flash record. Macro keys play from a third place, a play buffer that is reloaded from the newest flash record each time a macro key is pressed, so a committed change should work without a restart (not tested). The staging buffer is **not** loaded from flash: after a restart it does not hold the stored macros.

**V0104**: `0x0E` and `0x0F` work differently and the macro player is different code that was not read (section 10).

### 4.16 `0x0C` Macro count [CODE]

| | Byte | Value |
|---|---|---|
| Request | 0 | `0C` |
| Reply | 0 | `0C` |
| | 1 | `10` (16) |

A constant. Same in V0104. Example (reconstructed): request `0C`, then 31 × `00`; reply `0C 10`, then 30 × `00`.

### 4.17 `0x0D` Macro buffer size [CODE]

| | Byte | Value |
|---|---|---|
| Request | 0 | `0D` |
| Reply | 0 | `0D` |
| | 1–2 | `02 00` = 512, big-endian |

A constant. Same in V0104. Example (reconstructed): request `0D`, then 31 × `00`; reply `0D 02 00`, then 29 × `00`.

### 4.18 `0x0E` Macro buffer read [CODE]

| | Byte | Value |
|---|---|---|
| Request | 0 | `0E` |
| | 1–2 | offset, big-endian, 0–511 |
| | 3 | size, 1–28 |
| | 4–31 | `00` |
| Reply | 0–3 | echo |
| | 4 … 3 + size | bytes of the stored macro record |
| | 4 + size … 31 | echo |

What the keyboard does: reads `size` bytes from the newest macro record in flash at the given offset. It does not read the staging buffer. Changes nothing.

Hazards, as for `0x12`:

- **The size is not limited.** Above 28 it overruns the packet buffer into the key matrix state and the macro staging buffer.
- Offset + size is not checked against 512: a read past the end returns the flash that follows the record.
- An offset above 511 returns the packet unchanged.
- Between a `0x0F` data packet at offset 0 and the commit, the "newest record" is a new, still empty slot: reads return `FF` [CODE-derived]. Read only before a write session or after its commit.

Host rules: size 1–28, `offset + size <= 512`. The standard plan is 19 requests: offsets 0, 28, … 476 with size 28, then offset 504 with size 8.

**V0104**: a stub. If byte 2 is `00` and byte 3 is `1C` it writes the fixed text `qwertyuip` and two line feeds (`71 77 65 72 74 79 75 69 70 0A 0A`) into bytes 4–14; otherwise the packet returns unchanged. The stored macros cannot be read on V0104.

Examples (constructed; they show the macro image of section 4.19 after it has been committed, then the last request of a full read):

```
request  0E 00 00 1C, then 28 × 00
reply    0E 00 00 1C 68 69 00 01 01 28, then 22 × 00
request  0E 01 F8 08, then 28 × 00
reply    0E 01 F8 08, then 28 × 00
```

### 4.19 `0x0F` Macro buffer write [CODE]

| | Byte | Value |
|---|---|---|
| Request | 0 | `0F` |
| | 1–2 | offset, big-endian |
| | 3 | size |
| | 4–31 | data |
| Reply | 0–31 | echo, always |

The handler knows three kinds of packet, told apart by the offset:

**a. Start marker: offset 511 (`01 FF`), byte 4 not zero.** Fills the 512-byte staging buffer with `00` and zeroes a write counter. Byte 3 is not read. Use `0F 01 FF 01 FF`.

**b. Data: offset 0–510.** Copies bytes from the packet (from byte 4) into the staging buffer at the offset. How many bytes is decided by the **size rule**:

| Size byte | Bytes copied |
|---|---|
| 28 or more | the size byte itself. No upper limit: more than 28 copies RAM that lies behind the packet |
| 15–27 | size − 14, so 1–13 bytes |
| 14 | none |
| 0–13 | size − 14 taken as an unsigned byte: **242–255 bytes**, far more than the packet holds |

There is no check that offset + count stays inside the 512-byte staging buffer. The reason for the −14 is not known.

**A data packet with offset 0 does one more thing first:** it moves the flash log on to the next 512-byte record position (and erases sector 0x8A000, starting again at position 0, when the new position would be above 3328). So offset 0 means "a new record begins".

**c. Commit: offset 511, byte 4 zero.** Programs the whole 512-byte staging buffer into flash at the current record position. Use `0F 01 FF 01 00`.

In standard VIA, `0x0F` writes `size` bytes at `offset`, and the app brackets a write with two one-byte writes to the last buffer byte: `FF` first ("write in progress"), `00` last ("done"). This firmware took that bracket and gave it the meanings a and c. The data byte of a packet at offset 511 is never stored.

Hazards. Each one corrupts stored macros or RAM:

1. **A size of 0–27 does not do what it says.** Never send one.
2. **A size above 28**, or a data packet with `offset + 28 > 512`, writes outside the staging buffer or copies bytes from outside the packet.
3. **Offset 0 must be sent exactly once per write session.** A second one skips a record position and leaves it empty. The start-up search takes the first empty position as the end of the log [CODE: the log search], so macros committed after a skipped position would be lost at the next restart, and later writes would program over used flash.
4. **A commit without a data packet at offset 0 before it** programs the staging buffer over the existing record. Flash programming can only clear bits, so the result is a mix of both.
5. **A commit when the session did not fill the staging buffer** stores whatever the buffer held. It is not loaded from flash (section 4.15).
6. **Buffer byte 511 cannot be addressed directly.** Only a data packet that spans it writes it: offset 484 with size 28.
7. **The first four bytes of the image must not all be `FF`**: the start-up search would take the record for an empty slot (as in section 4.7).

The only sequence this file allows is in section 5.8: start marker, then the whole 512-byte image in 19 data packets that all have size 28 (offsets 0, 28, … 476, and a last one at 484 that overlaps the one before), then the commit.

When it takes effect: with the commit. Nothing else needs to be saved.

**V0104**: different code. The offset is used only to recognise 0 and 511; every data packet appends exactly 28 bytes at a running position, the size byte is not read, and the commit programs only as many bytes as were appended. The start marker resets the running position and does not clear the buffer. The sequence of section 5.8 would overrun the staging buffer on V0104 (section 10).

Examples (constructed). The image: macro 0 types "hi", macro 1 taps Enter; `68 69 00 01 01 28 00`, then 505 × `00`.

```
start marker       0F 01 FF 01 FF, then 27 × 00
data, offset 0     0F 00 00 1C 68 69 00 01 01 28, then 22 × 00
data, offset 28    0F 00 1C 1C, then 28 × 00
  …
data, offset 476   0F 01 DC 1C, then 28 × 00
data, offset 484   0F 01 E4 1C, then 28 × 00
commit             0F 01 FF 01, then 28 × 00
```

Every reply is identical to its request.

### 4.20 `0x10` Macro reset: handled, not used [CODE]

The jump-table entry for `0x10` is the reply code itself: the request comes back unchanged and nothing is done. Standard VIA clears all macros with this command; this firmware does not. This file never sends it. Same in V0104.

### 4.21 Command bytes that must not be sent

- `0x13`: section 4.8.
- `0x00`, `0x03`, `0x04`, `0x06`, `0x0A`, `0x0B` and every byte above `0x15`: no handler. In standard VIA these include "set keyboard value" (`0x03`), "get key code" (`0x04`), "key map reset" (`0x06`), "EEPROM reset" (`0x0A`) and "jump to bootloader" (`0x0B`). The stock firmware answers all of them with the fixed reply and does nothing [CODE, V0104, V0111 and V0112].

That they do nothing today is no reason to send them. A probe of unknown command bytes on the screen interface is the likely cause of a keyboard losing its clock artwork (`usb-comms.md` section 4.11), a custom or future firmware may implement the standard meanings, and the "not implemented" reply looks like a valid version answer. The implementation holds a fixed list of commands and cannot send anything else (section 6).

## 5. Operations

### 5.0 Common rules

- `exchange(packet)` means: write the report (section 2.3), read one report within 5 s, check it as in section 3.3 and with the checks of the command's subsection. A missing or failing reply **ends the operation at once: nothing further is sent.** Section 5.12 says what state that leaves.
- Every operation starts with: learn the firmware version from the device list (`bcdDevice`, section 10.4), find interface 1 (section 2.2), open it, drain (section 2.5), then step 5.1.
- Timeouts and waits are those of section 2.6.
- Nothing is retried and nothing is resent.
- Only operation 5.1 has run on hardware. All others are [CODE] and untested [VERIFY 11].

What each firmware version allows (reasons in section 10):

| Operation | V0111, V0112 | V0104 | Any other version (V0105, unknown) |
|---|---|---|---|
| 5.1 Detect | yes | yes (always 9) | yes |
| 5.2 Read the key map | yes | yes | yes, read only |
| 5.3 Change a key | yes | yes; older key numbering only, vendor codes differ | **no** |
| 5.4 Read lighting | yes | **no** (the replies are constants) | **no** |
| 5.5 Set lighting | yes | brightness, effect and speed only; each packet saves to flash | **no** |
| 5.6 Save | yes | not available, not needed | **no** |
| 5.7 Read macros | yes | **no** (stub) | **no** |
| 5.8 Write macros | yes | **no** | **no** |
| 5.9 Remap the knob | yes | yes, through 5.3 | **no** |
| 5.10 Read the key matrix | yes | yes | yes |

### 5.1 Detect the protocol version and the mode [HW on V0112]

1. `exchange(01)`. Check: reply byte 0 = `01`, byte 1 = `00`, bytes 3–31 = `00`.
2. `P` = reply byte 2.
3. Decide the mode:
   - Firmware V0104: `P` must be 9. Lighting uses the old form with the V0104 restrictions.
   - Firmware V0111 or V0112: `P` = 9 → old form, knob commands off. `P` = 11 → channel form, knob commands on. Any other `P` → channel form, knob commands off, and tell the user that config byte 49 holds an unexpected value and can be repaired through the screen interface (`usb-comms.md` section 5.2).
   - Any other firmware version: report `P`; allow only the read-only operations of the table above.
4. Keep `P` for the rest of this connection. The mode can change only through a key on the keyboard (0x5F8A held 3 s) or a screen-interface config write; the markers of sections 4.9 and 4.12 and the read-backs catch a change in between.

One exchange.

### 5.2 Read the whole key map [CODE]

1. 5.1.
2. `exchange(11)`: reply byte 1 must be `04`.
3. For each layer L = 0 … 3 and each (o, n) in (0, 28), (28, 28), … (196, 28), (224, 16): `exchange(12, offset 240 × L + o, size n)`; check reply bytes 0–3 against the request and that bytes 4 + n … 31 are `00`; append bytes 4 … 3 + n.
4. The 960 bytes are the key map. Checks on the result:
   - a layer whose 240 bytes are all `FF` means its flash log is blank or was misread: report it and refuse every key map write;
   - index 104 of every layer should be 0x5F8B or 0x7F0B (0x5F8D on V0104) and index 85 of layer 0 should be a layer key: if not, the key map is not a factory-derived one; warn, do not refuse.

38 exchanges.

### 5.3 Change one key [CODE]

Input: layer, row, column, new key code.

Before anything is sent:

- layer 0–3, row 0–7, column 0–14, and not index 104 (the slide switch);
- the code is not 0xFFFF; a code from the hazard list of section 6 has the user's explicit confirmation; a code the firmware does not act on (section 4.4) gets a warning;
- a backup of the whole key map exists on disk, read in this session (step 2).

1. 5.1.
2. If this session has no backup yet: read the key map (5.2 steps 2–4) and save it (format below). If saving fails, stop.
3. `exchange(12, offset 2 × (layer × 120 + row × 15 + column), size 2)` → the current code. If it equals the new code, stop: nothing to do.
4. `exchange(05, layer, row, column, code)`. The reply must equal the request.
5. `exchange(12, …)` as in step 3. It must return the new code. If not: report a mismatch with both values. Do not send the `0x05` again.

Three exchanges per key after the backup. Several keys: repeat steps 3–5 key by key and stop at the first failure. Restoring a backup is the same loop over the keys that differ.

Key map backup file, in the style of the config backups (`usb-comms.md` section 5.7):

```json
{ "keymap_hex": "<1920 hex digits: the 960 bytes as read>", "firmware": "0112", "protocol": 11, "read_at": "2026-12-03 18:59:10" }
```

File name `keymap-backup-YYYYMMDD-HHMMSS.json`; never overwrite an existing file. **A backup is restored only to a keyboard with the same firmware version**: the vendor codes from 0x5F85 on mean different things in V0104 (section 10.3).

### 5.4 Read the lighting values [CODE]

1. 5.1 → the form.
2. Four exchanges `08`, one per value, in that form, with the `FF FF` markers (section 4.12).
3. For each reply: check that it was answered (marker rule) and that the value is in range.
4. Convert to the record's units: brightness level (old form: reply / 8), effect, speed `cfg[3]` (channel form: 4 − reply; old form: the table in 4.11, where a reply of 3 is reported as "0 or 1"), colour index and saturation.

Five exchanges. The values are the keyboard's current ones, saved or not.

### 5.5 Set a lighting value [CODE]

1. 5.1 → the form.
2. Check the value against the host ranges of section 4.13. In the old form, speed `cfg[3]` = 4 cannot be set: refuse it.
3. `exchange(07, …)`. The reply must equal the request.
4. `exchange(08, …)` for the same value. Compare with what was sent (old form: brightness comes back as sent when a multiple of 8 was sent; speed comes back as 3, 3, 2, 1 for a sent 3, 2, 1, 0). A mismatch is reported; nothing is retried.
5. The value is live and **not saved**. Show that until 5.6 or a screen-interface config write has stored it.

On V0111 and V0112 a `0x07` writes no flash, so it may follow a slider. Send at most one value per 50 ms and always the latest [ASSUMED].

On V0104: brightness, effect and speed only; step 4 is skipped (the gets are constants); every packet is a flash write, so send one per finished user action. The result can be checked only through the screen interface.

### 5.6 Save the lighting values [CODE]

1. `exchange(09)`. The reply must equal the request.
2. Wait 4 s. During the wait do not send a screen-interface config write.
3. Proof, through the screen interface: read the config record (`usb-comms.md` section 5.1) and compare bytes 1, 2, 3, 9 and 47 with the values that 5.4 returns now. If they differ, wait 2 s and read once more; if they still differ, report "not saved". Without this step the program can only say "save requested".

### 5.7 Read the macros [CODE]

1. 5.1.
2. `exchange(0C)`: reply byte 1 must be `10`. `exchange(0D)`: reply bytes 1–2 must be `02 00`.
3. For o = 0, 28, … 476: `exchange(0E, offset o, size 28)`; then `exchange(0E, offset 504, size 8)`. Check the echo bytes; append the data.
4. The 512 bytes are the stored macro buffer. All `FF` means an empty or blank record: report it.

22 exchanges.

### 5.8 Write the macros [CODE]

Input: a 512-byte image. The whole buffer is always written; there is no partial write.

Before anything is sent: firmware V0111 or V0112; byte 511 of the image is `00` and its first four bytes are not all `FF`; the user has confirmed that all 16 macros are replaced.

1. 5.1.
2. Read the stored macros (5.7 steps 2–4) and save them as a backup file (`macros-backup-YYYYMMDD-HHMMSS.json` with `macros_hex`, `firmware`, `read_at`). If saving fails, stop.
3. `exchange(0F 01 FF 01 FF)`: start marker.
4. `exchange(0F, offset 0, size 28, image[0..28])`. **From here until step 7 the operation is not cancelled.**
5. For o = 28, 56, … 476: `exchange(0F, offset o, size 28, image[o..o+28])`.
6. `exchange(0F, offset 484, size 28, image[484..512])`. This packet overlaps the previous one by 20 bytes and is the only way to fill bytes 504–511 with a size of 28.
7. `exchange(0F 01 FF 01 00)`: commit.
8. Read the macros again (5.7 step 3) and compare with the image. A mismatch is reported; nothing is retried.

Every packet in steps 4–6 has the size byte `1C`. The size rule of section 4.19 makes every other size unsafe. 21 write exchanges, then 19 reads.

### 5.9 Remap the knob [CODE]

The knob's two directions are the key map entries (7,0), anticlockwise, and (7,1), clockwise, of each layer. A turn uses the entry of the layer that is active: layer 0 normally, layer 1 while Fn is held.

Use 5.3 with row 7 and column 0 or 1. This works in both modes and needs no `0x14` / `0x15`.

Alternative, only when `P` = 11: read with `0x14` and write with `0x15` (sections 4.9, 4.10), followed by a read-back with `0x14`. It reaches the same bytes. There is no reason to prefer it.

The knob's push switch is probably the ordinary key (0,14) [ASSUMED].

### 5.10 Read the live key matrix [CODE]

1. 5.1.
2. Repeat, at most every 20 ms, until the user closes the view: `exchange(02 03)`; check reply byte 0 = `02` and byte 1 = `04` (`03` on V0104; accept either on an unknown version); decode bytes 2–17 as in section 4.3.
3. Stop at the first failed exchange.

A knob step appears in exactly one reply. Nothing is changed on the keyboard, but keys pressed during the test are also typed into whatever program has the focus.

### 5.11 How this relates to the config record on the screen interface

| | Screen interface (`usb-comms.md`) | VIA interface |
|---|---|---|
| Reads | the **stored** record, all 64 bytes: `0x05` there [HW, thousands of reads] | the **RAM copy**, four values: `0x08` [CODE] |
| Writes | a whole new record: `0x06` there [HW]. One flash write per call; also sets the keyboard's clock | one value in RAM: `0x07` [CODE]. No flash write (V0111, V0112) |
| Saving | the write is the save | `0x09`, about 3 s later |
| Covers | every setting, the frame counts, the time, bytes 48 and 49 | brightness, effect, speed, colour index and saturation |

**The screen interface is the more reliable way to read settings.** It is proven, it shows the real colour (bytes 6–8) and the colour mode (byte 5), and it works the same on all analysed firmware versions. Use VIA's `0x08` when the unsaved, live state matters, and never on V0104.

**VIA is the only way** to read or change the key map, the knob mapping and the macros, and to read the key matrix.

For lighting the two can be combined. A use that fits the editor [ASSUMED]: preview with `0x07` while the user drags a control, then store the result with one screen-interface config write built from the same values. That write reloads the RAM copy from the new record, so no `0x09` is needed and both views agree afterwards.

Rules for mixing the two:

1. After a `0x07`, a screen-interface read does not show the new value until the record has been saved.
2. A screen-interface config write discards unsaved VIA values, unless its payload carries them.
3. After `0x09`, wait 4 s before reading or writing the record through the screen interface.
4. The firmware reads `cfg[49]` on every lighting and knob command, so a config write that changes byte 49 changes the VIA mode at once. This implementation never writes byte 49, apart from the documented repair in `usb-comms.md` section 5.2.
5. Never run a VIA exchange while a screen-interface operation is in progress (section 2.5, rule 7).

Cross-checks that cost nothing: `P` from 5.1 should equal byte 49 of the record [HW: it did, twice]; the firmware version from `bcdDevice` should equal bytes 28–29 of the device block (section 10.4).

### 5.12 Stopping halfway: states and recovery

After a missing or unexpected reply the program sends nothing more on that connection. The next operation starts with a new connection and 5.1.

| Operation, stopped at | State of the keyboard | Recovery |
|---|---|---|
| Any read (5.1, 5.2, 5.4, 5.7, 5.10) | Unchanged | Try again |
| 5.3: `0x05` not answered | The key may or may not have changed, in RAM and in flash | Read the key (5.2 or one `0x12`) and compare with the backup |
| 5.3: read-back differs | The key holds what the read-back shows | Report; the user decides. Never resend blindly |
| 5.3: stopped in the middle of several keys | The keys before the failure are changed, the rest are not | Read the key map; continue or restore from the backup |
| 5.5: `0x07` not answered | The value may or may not have changed in RAM. Nothing stored (V0111, V0112) | 5.4. A replug returns to the stored values |
| 5.6: `0x09` not answered | A save may or may not follow | Wait 4 s, read the record through the screen interface |
| 5.8: start marker not answered | Staging buffer possibly cleared. Nothing stored | Start again |
| 5.8: stopped after the offset-0 packet, before the commit | The flash log has moved to a new, empty record and nothing was programmed. Until the next restart `0x0E` reads `FF` and macro keys play nothing useful. At the next restart the firmware should find the previous record again [CODE-derived] [VERIFY 12] | **Unplug and replug the keyboard before any further macro write.** Then read (5.7) and compare with the backup |
| 5.8: commit not answered | The record was probably programmed | Replug, read (5.7), compare with the image and with the backup |
| 5.8: read-back differs | Stored macros are damaged or old | Replug, then run 5.8 again with the image or with the backup |
| Program or PC dies | As the row for the step it was in | Backups are on disk |
| Cable pulled during a `0x05` or a commit | A flash record may be half written | Replug, read, compare with the backup, write again |

## 6. Safety rules for an implementation

1. **A fixed list of fourteen commands.** The code can put only these values in byte 0: `01`, `02`, `05`, `07`, `08`, `09`, `0C`, `0D`, `0E`, `0F`, `11`, `12`, `14`, `15`. No "send raw packet" function, no command scan, no probing. `0x10` and `0x13` are handled by the firmware and are still not in the list.
2. **Never send a command the firmware does not handle.** Besides rule 1 this means: no `0x09`, `0x14` or `0x15` on V0104, and no `0x14` / `0x15` unless the protocol version read in this connection is 11.
3. **Read the firmware version before the first packet** and apply the table of section 5.0. A version other than 0x0104, 0x0111 or 0x0112 gets the read-only operations and nothing else. V0105 exists and has not been analysed (section 10.5).
4. **Treat everything except `0x01` as untested until it has been verified.** Each operation other than 5.1 stays behind an explicit "untested on hardware" confirmation until its step of the checklist in section 8.3 has passed. The first run of every state-changing operation needs the user's go-ahead at that moment.
5. **Do not assume standard-VIA semantics** for anything. Sections 4.3, 4.8, 4.11, 4.19 and 4.20 list where the firmware differs; there may be more.
6. **One exchange at a time, from one thread; stop on the first failure; never retry or resend.** No VIA exchange while a screen-interface operation runs.
7. **Always send 32 packet bytes, and always read the reply** before the next request or before closing the device.
8. **Enforce the bounds the firmware does not:** `0x12` and `0x0E`: size 1–28; `0x12`: no read across a multiple of 240; `0x0E`: `offset + size <= 512`; `0x05`: layer 0–3, row 0–7, column 0–14; `0x14` / `0x15`: layer 0–3; lighting values within the ranges of section 4.13; colour index 0–8.
9. **Key codes.** Never write 0xFFFF. Never write to index 104 (the slide switch). Ask for explicit confirmation, naming the consequence, before writing any of these to any key or to the knob:
   - 0x5F8A / 0x7F0A (held 3 s: mode switch and factory reset of key maps, macros and lighting);
   - 0x5C00 / 0x7C00 (held 3 s with Fn: factory reset);
   - 0x5F80–0x5F83 / 0x7F00–0x7F03 (wireless: restarts and pairing);
   - 0x5F88 / 0x7F08 (changes the key scan mode);
   - 0x5F8B / 0x7F0B (the slide switch's code: changes the Win/Mac layout);
   - any change that removes the last "layer 1 while held" key from layer 0 (the Fn layer becomes unreachable from the keyboard, and most settings keys save only when such a key is released).
   On V0104 every code from 0x5C00 up needs the confirmation, because its vendor codes were not all read.
10. **Back up the key map to disk before the first key map write of a session**, and refuse to write when the backup fails or a layer reads as blank. Restore a backup only to the firmware version it was read from.
11. **Macro writes** use only the sequence of section 5.8: every data packet has size 28, offset 0 is sent exactly once, the sequence is not cancelled between its first data packet and the commit, and a backup is saved first. After a macro write that did not reach its commit, refuse further macro writes until the keyboard has been replugged. No macro write on V0104.
12. **Flash wear.** `0x05` / `0x15`: only keys that differ. `0x09`: once per user action. On V0104 the same holds for `0x07`.
13. **Never report success from an echo.** A result message says "read back and matched" only after the read-back, and "save requested" unless step 3 of 5.6 was done.
14. **Only the wired keyboard, VID 320F PID 5055, usage page 0xFF60.** Refuse when several match. Tell the user to close the VIA app first.

## 7. Rust implementation outline

The crate today: library `gmk87_assets` (edition 2024) with the GUI-independent core, and a GUI binary on the pinned Rune toolkit. `src/usb/` already holds an implementation of `usb-comms.md` in the layout that file proposes (`packet.rs`, `record.rs`, `frame.rs`, `transport.rs`, `link.rs`, `ops.rs`, `worker.rs`, `mock.rs`, plus `backup.rs` and `tests.rs`). `hidapi` 2.6.7 is an optional dependency behind the `hid` feature (on Linux with the pure-Rust `linux-native-basic-udev` backend), and `jiff` supplies local time. Errors in `usb/` are the enum `UsbError` with a hand-written `Display`.

The VIA layer goes **beside** that code and changes none of it. It reuses `UsbError`, `Found`, `Confirmed`, `hex`, the constants `VENDOR_ID` / `PRODUCT_ID`, and the backup-file pattern.

### 7.1 Module layout

```
src/usb/
  mod.rs … worker.rs    the screen interface, as in usb-comms.md section 7.1 (unchanged)
  via/
    mod.rs        constants, ViaError, Firmware, Dialect, re-exports
    packet.rs     ViaCommand, ViaPacket, check_reply
    keycode.rs    Keycode, Kind, Risk, CheckedKeycode, the code tables of section 4.4
    keymap.rs     KeyAddr, Keymap, backup JSON
    lighting.rs   LightingForm, LightingId, LightingValue, conversions, PALETTE, WHEEL
    matrix.rs     MatrixState, Turn
    macros.rs     MacroBuffer
    transport.rs  ViaTransport trait; HidapiViaTransport, find, open (behind the `hid` feature)
    link.rs       ViaLink<T>: the only code that performs exchanges; one typed method per command
    ops.rs        the operations of section 5
    mock.rs       MockVia: a ViaTransport that behaves like the firmware, per version
    tests.rs
```

The only line outside `via/` is `pub mod via;` in `src/usb/mod.rs`. Nothing under `via/` depends on Rune. `cargo test --lib --no-default-features` must run every VIA test with no HID library present, as it does for the screen code.

If the screen files are ever moved into `src/usb/screen/`, `via/` is not affected. That move is not needed.

### 7.2 HID access

`hidapi`, as chosen in `usb-comms.md` section 7.2, for the same reasons. What matters for this interface (section 2.3): the report has no ID, so the transport writes 33 bytes with `00` first and expects 32 bytes back. Details that were read in the crate's 2.6.7 source and not run [VERIFY 1]:

- Linux `linux-native` backends: `write()` and `read()` on the hidraw node, unchanged. This is the path `via_version.py` proved, apart from the crate itself.
- macOS: the backend drops the leading `00` and returns the length it was given.
- Windows, bundled C backend (what `Cargo.toml` selects today outside Linux): pads the buffer to the system's output report length and returns the system's byte count. Windows, `windows-native` backend: returns 0 when the write completes at once. **Do not compare the written count with 33 on Windows.**

### 7.3 Constants

```rust
pub const INTERFACE: i32 = 1;
pub const USAGE_PAGE: u16 = 0xFF60;
pub const USAGE: u16 = 0x61;
pub const PACKET_LEN: usize = 32;
/// Data bytes of a 0x0E, 0x0F or 0x12 packet (bytes 4..32).
pub const DATA_MAX: usize = 28;
pub const LAYERS: usize = 4;
pub const ROWS: usize = 8;
pub const COLS: usize = 15;
pub const KEYS_PER_LAYER: usize = ROWS * COLS;        // 120
pub const LAYER_BYTES: usize = 2 * KEYS_PER_LAYER;    // 240
pub const KEYMAP_BYTES: usize = LAYERS * LAYER_BYTES; // 960
pub const MACRO_COUNT: usize = 16;
pub const MACRO_BYTES: usize = 512;
pub const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
pub const DRAIN_TIMEOUT: Duration = Duration::from_millis(50);
pub const DRAIN_LIMIT: usize = 16;
/// After 0x09, before the save can be relied on.
pub const SAVE_WAIT: Duration = Duration::from_secs(4);
pub const MATRIX_POLL: Duration = Duration::from_millis(20);
```

(`crate::usb::via::INTERFACE` and `crate::usb::INTERFACE` are different constants; refer to them by path.)

### 7.4 Firmware version and mode

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Firmware { V0104, V0111, V0112, Other(u16) }

impl Firmware {
    /// From the USB descriptor's bcdDevice (`Found::firmware_version`).
    pub fn from_bcd(v: u16) -> Firmware {
        match v { 0x0104 => Firmware::V0104, 0x0111 => Firmware::V0111, 0x0112 => Firmware::V0112, v => Firmware::Other(v) }
    }
    /// V0111 and V0112: the behaviour of sections 1-8.
    pub fn is_current(self) -> bool { matches!(self, Firmware::V0111 | Firmware::V0112) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightingForm {
    /// Byte 1 = 03, value IDs 01-04.
    Channel,
    /// Value IDs 80-83.
    Old,
    /// V0104: old IDs, sets save at once, colour set does nothing, gets are constants.
    OldV0104,
}

/// What a connection knows after 5.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dialect { pub firmware: Firmware, pub protocol: u8 }

impl Dialect {
    /// `None` for a firmware version that was not analysed.
    pub fn lighting_form(&self) -> Option<LightingForm> {
        match (self.firmware, self.protocol) {
            (Firmware::V0104, _) => Some(LightingForm::OldV0104),
            (Firmware::V0111 | Firmware::V0112, 9) => Some(LightingForm::Old),
            (Firmware::V0111 | Firmware::V0112, _) => Some(LightingForm::Channel),
            (Firmware::Other(_), _) => None,
        }
    }
    pub fn knob_commands(&self) -> bool { self.firmware.is_current() && self.protocol == 11 }
    /// Byte 49 holds something the firmware never puts there (seen: FF).
    pub fn needs_repair(&self) -> bool { self.firmware.is_current() && !matches!(self.protocol, 9 | 11) }
}
```

How the mode is handled: `ViaLink::protocol_version()` sends `0x01` and stores the answer in the link. Every method that depends on the mode (`lighting_get`, `lighting_set`, `knob_read`, `knob_write`) reads the stored `Dialect` and returns an error when `protocol_version()` has not been called on this link. A link lives for one job, so the mode is read once per job. A mode change in the middle is caught by the markers and read-backs, never assumed away. The gate of section 5.0 is one function, `fn allows(firmware: Firmware, op: Op) -> bool`, used by every operation before its first packet.

### 7.5 Packets

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ViaCommand {
    ProtocolVersion = 0x01,
    MatrixState = 0x02,
    SetKeycode = 0x05,
    LightingSet = 0x07,
    LightingGet = 0x08,
    LightingSave = 0x09,
    MacroCount = 0x0C,
    MacroBufferSize = 0x0D,
    MacroRead = 0x0E,
    MacroWrite = 0x0F,
    LayerCount = 0x11,
    KeymapRead = 0x12,
    KnobRead = 0x14,
    KnobWrite = 0x15,
}

impl ViaCommand {
    /// For decoding only (log output). Nothing builds a `ViaPacket` from a raw byte.
    pub fn from_byte(b: u8) -> Option<ViaCommand> { /* match on the fourteen values */ }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ViaPacket([u8; PACKET_LEN]);

impl ViaPacket {
    /// Private to `via`: only `ViaLink`'s typed methods build packets. `args` are bytes 1.. .
    pub(super) fn new(cmd: ViaCommand, args: &[u8]) -> Result<ViaPacket, UsbError> {
        if args.len() > PACKET_LEN - 1 {
            return Err(UsbError::Invalid(format!("{} argument bytes", args.len())));
        }
        let mut p = [0u8; PACKET_LEN];
        p[0] = cmd as u8;
        p[1..1 + args.len()].copy_from_slice(args);
        Ok(ViaPacket(p))
    }
    pub fn bytes(&self) -> &[u8; PACKET_LEN] { &self.0 }
    /// The first 8 bytes, for error values (`UsbError::NoReply { sent, .. }` and the like).
    pub fn head(&self) -> [u8; 8] { self.0[..8].try_into().unwrap() }
}

/// Section 3.3, rules 1-4. `may_change` has bit i set when the handler may write reply byte i.
pub fn check_reply(sent: &ViaPacket, got: &[u8], may_change: u32) -> Result<[u8; PACKET_LEN], ViaError> {
    let want = sent.bytes();
    let bad = || ViaError::Usb(UsbError::BadReply { sent: sent.head(), got: got.to_vec() });
    let rep: [u8; PACKET_LEN] = got.try_into().map_err(|_| bad())?;
    let same_but = |skip: u32| (0..PACKET_LEN).all(|i| skip >> i & 1 == 1 || rep[i] == want[i]);
    if want[0] != 0x01 && rep[0] == 0x01 && rep[2] == 0x09 && same_but(0b101) {
        return Err(ViaError::Unhandled { sent: sent.head() });
    }
    if rep[0] != want[0] || !same_but(may_change) {
        return Err(bad());
    }
    Ok(rep)
}
```

### 7.6 Errors

Same style as `UsbError`: a plain enum, hand-written `Display` with one plain sentence per variant, so the GUI shows `err.to_string()` and can still match.

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViaError {
    /// NotFound, Ambiguous, Io, NoReply, BadReply, Stopped, Invalid, Mismatch, Backup: as on the screen interface.
    Usb(UsbError),
    /// The fixed "not implemented" reply (byte 0 = 01, byte 2 = 09) to a command other than 0x01.
    Unhandled { sent: [u8; 8] },
    /// The request came back with its marker bytes untouched: wrong mode, or ignored.
    NotAnswered { sent: [u8; 8] },
    /// An answer outside the documented range (a layer count other than 4, an effect of 40, ...).
    OutOfRange { what: &'static str, got: Vec<u8> },
    /// This firmware version does not allow the operation (section 5.0).
    Firmware { version: u16, what: &'static str },
    /// The protocol version does not allow the command (0x14 / 0x15 need 11), or it was never read.
    Mode { protocol: Option<u8>, what: &'static str },
    /// A key code or position that is refused, or that needs a confirmation it did not get.
    Keycode { code: u16, risk: Risk },
    /// A macro write did not reach its commit. No further macro write until a replug.
    MacroSessionBroken,
}

impl From<UsbError> for ViaError { fn from(e: UsbError) -> ViaError { ViaError::Usb(e) } }
impl std::fmt::Display for ViaError { /* one plain sentence per variant */ }
impl std::error::Error for ViaError {}
```

### 7.7 Key codes, key map, matrix, macros, lighting

```rust
/// A 16-bit key code as the key map stores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Keycode(pub u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    None, Key, Modifier, System, Media, Mouse, ShiftedKey,
    LayerHold(u8), LayerTapSpace(u8), LayerTo(u8), LayerToggle(u8), LayerOneShot(u8), LayerTapToggle(u8),
    Option, Lighting, SpaceCadet, Macro(u8), Vendor(u8),
    /// The firmware sends an empty report for it.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    None,
    /// Accepted by the firmware, does nothing (0x7700, 0x7013, tap-toggle, unknown codes).
    DoesNothing,
    /// Rule 9 of section 6. The text names the consequence for the confirm dialog.
    NeedsConfirmation(&'static str),
    /// 0xFFFF.
    Refused(&'static str),
}

impl Keycode {
    pub const NONE: Keycode = Keycode(0x0000);
    pub const MUTE: Keycode = Keycode(0x00A8);
    pub const VOLUME_UP: Keycode = Keycode(0x00A9);
    pub const VOLUME_DOWN: Keycode = Keycode(0x00AA);
    pub const FN_STORED: Keycode = Keycode(0x5F10);
    pub const FN_MODE_9: Keycode = Keycode(0x5101);
    pub const FN_MODE_11: Keycode = Keycode(0x5221);
    pub const RESET: Keycode = Keycode(0x5C00);
    pub const NKRO_TOGGLE: Keycode = Keycode(0x5C14);
    pub const MACRO_0: Keycode = Keycode(0x5F12);
    pub const VENDOR_0: Keycode = Keycode(0x5F80);        // 2.4G MODE
    pub const KEY_SCAN_MODE: Keycode = Keycode(0x5F88);
    pub const VIA_MODE_SWITCH: Keycode = Keycode(0x5F8A); // held 3 s: factory reset
    pub const SLIDE_SWITCH: Keycode = Keycode(0x5F8B);
    // ... one constant per row of the tables in section 4.4, in the older numbering

    pub fn to_bytes(self) -> [u8; 2] { self.0.to_be_bytes() }
    pub fn from_bytes(b: [u8; 2]) -> Keycode { Keycode(u16::from_be_bytes(b)) }

    /// The older-numbering code the firmware dispatches on: protocol-11 numbers are converted as
    /// the firmware converts them (0x7F00 + n -> 0x5F80 + n, 0x7820 + n -> 0x5CC2 + n, ...).
    /// V0104 accepts the older numbering only, so there nothing is converted.
    pub fn canonical(self, firmware: Firmware) -> Keycode;
    pub fn kind(self, firmware: Firmware) -> Kind;
    pub fn risk(self, firmware: Firmware) -> Risk;
    /// A short label for the GUI: "A", "Volume up", "Fn (layer 1)", "Macro 3", "0x7F0A VIA V2 V3".
    pub fn label(self, firmware: Firmware) -> String;

    /// The only way to get a code that `ViaLink` will write.
    pub fn checked(self, firmware: Firmware, ok: Option<Confirmed>) -> Result<CheckedKeycode, ViaError> {
        match (self.risk(firmware), ok) {
            (Risk::None | Risk::DoesNothing, _) | (Risk::NeedsConfirmation(_), Some(_)) => Ok(CheckedKeycode(self)),
            (risk, _) => Err(ViaError::Keycode { code: self.0, risk }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckedKeycode(Keycode);

/// A position in the key map. Cannot hold an out-of-range value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyAddr { layer: u8, row: u8, col: u8 }

impl KeyAddr {
    pub const SLIDE_SWITCH_INDEX: usize = 104; // (6,14)
    pub const FN_INDEX: usize = 85;            // (5,10)
    pub fn new(layer: u8, row: u8, col: u8) -> Result<KeyAddr, UsbError>; // layer < 4, row < 8, col < 15
    pub fn knob(layer: u8, turn: Turn) -> Result<KeyAddr, UsbError>;      // row 7, column 0 or 1
    pub fn index(self) -> usize { self.row as usize * COLS + self.col as usize }
    pub fn global(self) -> usize { self.layer as usize * KEYS_PER_LAYER + self.index() }
    pub fn offset(self) -> u16 { 2 * self.global() as u16 }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Keymap(pub(super) [u8; KEYMAP_BYTES]);

impl Keymap {
    pub fn get(&self, at: KeyAddr) -> Keycode;
    pub fn layer(&self, layer: u8) -> &[u8];
    pub fn layer_is_blank(&self, layer: u8) -> bool;                       // 240 x FF
    /// Keys that differ, as (position, code here, code in `other`).
    pub fn diff(&self, other: &Keymap) -> Vec<(KeyAddr, Keycode, Keycode)>;
    pub fn to_hex(&self) -> String;                                        // 1920 lowercase hex digits
    pub fn from_hex(text: &str) -> Result<Keymap, String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn { Anticlockwise, Clockwise }

/// Reply bytes 2..32 of command 0x02.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatrixState(pub [u8; 30]);

impl MatrixState {
    pub fn is_down(&self, row: u8, col: u8) -> bool {
        let (hi, lo) = (self.0[2 * row as usize], self.0[2 * row as usize + 1]);
        if col < 8 { lo >> col & 1 == 1 } else { hi >> (col - 8) & 1 == 1 }
    }
    pub fn pressed(&self) -> Vec<(u8, u8)>;      // rows 0-6 only
    pub fn knob(&self) -> Option<Turn>;          // row 7, column 0 or 1; both set -> None plus a log line
}

#[derive(Clone, PartialEq, Eq)]
pub struct MacroBuffer(pub(super) [u8; MACRO_BYTES]);

impl MacroBuffer {
    pub fn from_bytes(bytes: [u8; MACRO_BYTES]) -> MacroBuffer;
    /// The byte strings between the 00 terminators, at most 16.
    pub fn macros(&self) -> Vec<&[u8]>;
    /// Joins up to 16 macros with 00 terminators. Refuses more than 511 bytes in all, a 00 inside
    /// a macro, and an image that starts with four FF.
    pub fn from_macros(macros: &[Vec<u8>]) -> Result<MacroBuffer, UsbError>;
    /// The 19 data packets of section 5.8: offsets 0, 28, ... 476, then 484. Always 28 bytes.
    pub fn chunks(&self) -> Vec<(u16, [u8; DATA_MAX])>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightingId { Brightness, Effect, Speed, Colour }

/// Values in the config record's own units (usb-comms.md section 4.4), whatever the form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightingValue {
    /// `cfg[2]`, 0-9.
    Brightness(u8),
    /// `cfg[1]`, 0-18.
    Effect(u8),
    /// `cfg[3]`, 0 fastest - 4 slowest.
    Speed(u8),
    /// `cfg[9]` and 255 - `cfg[47]`. To set: palette index 0-8. As read: 0-45 is possible.
    Colour { index: u8, saturation: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LightingReading {
    pub value: LightingValue,
    /// Old form, speed reply 3: the record value is 0 or 1; `value` holds 0.
    pub speed_ambiguous: bool,
}

pub const PALETTE: [[u8; 3]; 9] = [ /* section 4.11 */ ];
/// (standard-VIA hue, [r, g, b]) of the colour key's 46 positions.
pub const WHEEL: [(u8, [u8; 3]); 46] = [ /* section 4.11 */ ];

impl LightingValue {
    pub fn id(self) -> LightingId;
    /// Host ranges of section 4.13; `Speed(4)` is refused in the old forms, `Colour` on V0104.
    pub fn check(self, form: LightingForm) -> Result<(), UsbError>;
    /// Argument bytes 1.. of a 0x07 packet.
    pub(super) fn set_args(self, form: LightingForm) -> Vec<u8>;
    /// Argument bytes 1.. of a 0x08 packet, markers included.
    pub(super) fn get_args(id: LightingId, form: LightingForm) -> Vec<u8>;
    /// From the two answer bytes of a 0x08 reply. `NotAnswered` when the markers are untouched.
    pub(super) fn from_reply(id: LightingId, form: LightingForm, answer: [u8; 2], sent: [u8; 8])
        -> Result<LightingReading, ViaError>;
}
```

`record.rs` already has `BACKLIGHT_EFFECTS`, `BRIGHTNESS_MAX`, `SPEED_MAX` and `WHEEL_MAX`; use them, do not repeat them.

### 7.8 Transport

`usb-comms.md` section 7.7 fixes its `Transport` trait to 64-byte reports, so the VIA layer has its own trait of the same shape for 32-byte packets. The report-number byte is the transport's business, not the protocol's.

```rust
/// Interface 1 in the form of section 2.3: 32 packet bytes out, 32 packet bytes in.
pub trait ViaTransport {
    /// Send one packet. Anything but a complete write is an error.
    fn write(&mut self, packet: &[u8; PACKET_LEN]) -> Result<(), UsbError>;
    /// Wait up to `timeout` for one input report. `Ok(None)` means the time ran out.
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, UsbError>;
    /// The waits of section 2.6. The mock overrides this so tests do not sleep.
    fn pause(&mut self, d: Duration) { std::thread::sleep(d) }
}

#[cfg(feature = "hid")]
pub struct HidapiViaTransport { dev: hidapi::HidDevice }

#[cfg(feature = "hid")]
impl ViaTransport for HidapiViaTransport {
    fn write(&mut self, packet: &[u8; PACKET_LEN]) -> Result<(), UsbError> {
        let mut report = [0u8; PACKET_LEN + 1];          // report number 0, then the packet
        report[1..].copy_from_slice(packet);
        match self.dev.write(&report) {
            Ok(n) if n == report.len() || cfg!(windows) => Ok(()),   // section 7.2
            Ok(n) => Err(UsbError::Io(format!("wrote {n} of {} bytes to the keyboard", report.len()))),
            Err(e) => Err(UsbError::Io(format!("writing to the keyboard: {e}"))),
        }
    }

    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, UsbError> {
        let mut buf = [0u8; 64];
        let ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        match self.dev.read_timeout(&mut buf, ms) {
            Ok(0) => Ok(None),
            Ok(n) => Ok(Some(buf[..n].to_vec())),
            Err(e) => Err(UsbError::Io(format!("reading from the keyboard: {e}"))),
        }
    }
}

/// An opened VIA interface and what the device list said about it (`Found` is the screen code's type).
pub struct OpenedVia { pub transport: Box<dyn ViaTransport + Send>, pub found: Option<Found> }

/// The VIA interface of every connected keyboard. Reads the device list only.
#[cfg(feature = "hid")]
pub fn find() -> Result<Vec<Found>, UsbError>;   // VID, PID, usage_page 0xFF60, usage 0x61, interface 1 or unreported
/// `NotFound` with none, `Ambiguous` with several.
#[cfg(feature = "hid")]
pub fn open() -> Result<OpenedVia, UsbError>;
```

`Found::firmware_version` (the `bcdDevice`) is where `Firmware::from_bcd` gets its input.

### 7.9 Link

`ViaLink` owns the transport and is the only place that writes to it. Its public methods are the fourteen commands, with the bounds of section 6 built in. There is no public method that takes a command byte.

```rust
pub struct ViaLink<T: ViaTransport> {
    t: T,
    firmware: Firmware,
    protocol: Option<u8>,
    exchanges: u64,
    stopped: bool,
}

impl<T: ViaTransport> ViaLink<T> {
    /// Drains: read(50 ms) until None; more than 16 reports is an error.
    pub fn new(t: T, firmware_version: u16) -> Result<ViaLink<T>, ViaError>;

    fn exchange(&mut self, cmd: ViaCommand, args: &[u8], may_change: u32) -> Result<[u8; PACKET_LEN], ViaError> {
        if self.stopped { return Err(UsbError::Stopped.into()); }
        let result = (|| {
            let p = ViaPacket::new(cmd, args)?;
            self.t.write(p.bytes())?;
            let t0 = std::time::Instant::now();
            match self.t.read(REPLY_TIMEOUT)? {
                None => Err(UsbError::NoReply { sent: p.head(), waited: t0.elapsed() }.into()),
                Some(got) => check_reply(&p, &got, may_change),
            }
        })();
        match &result {
            Ok(_) => self.exchanges += 1,
            Err(ViaError::Usb(UsbError::Invalid(_))) => {}   // nothing was sent
            Err(_) => self.stopped = true,                    // never send again on this link
        }
        result
    }

    pub fn firmware(&self) -> Firmware;
    /// 0x01. Stores the answer.
    pub fn protocol_version(&mut self) -> Result<Dialect, ViaError>;
    pub fn dialect(&self) -> Result<Dialect, ViaError>;                    // Mode { protocol: None } before 0x01

    /// 0x02. Reply byte 1 must be 04 (03 on V0104; either on an unknown version).
    pub fn matrix_state(&mut self) -> Result<MatrixState, ViaError>;
    /// 0x11. The answer must be 4.
    pub fn layer_count(&mut self) -> Result<(), ViaError>;
    /// 0x12. `start + size <= 240`, size 1-28 and even, start even.
    pub fn keymap_read(&mut self, layer: u8, start: u8, size: u8) -> Result<Vec<u8>, ViaError>;
    /// 0x05. Refuses index 104. The reply must equal the request.
    pub fn set_keycode(&mut self, at: KeyAddr, code: CheckedKeycode) -> Result<(), ViaError>;
    /// 0x14, only when `dialect().knob_commands()`. `NotAnswered` when FF FF comes back.
    pub fn knob_read(&mut self, layer: u8, turn: Turn) -> Result<Keycode, ViaError>;
    /// 0x15, same condition.
    pub fn knob_write(&mut self, layer: u8, turn: Turn, code: CheckedKeycode) -> Result<(), ViaError>;

    /// 0x08. Not on V0104 or an unknown version.
    pub fn lighting_get(&mut self, id: LightingId) -> Result<LightingReading, ViaError>;
    /// 0x07. Not on an unknown version; no colour on V0104.
    pub fn lighting_set(&mut self, value: LightingValue) -> Result<(), ViaError>;
    /// 0x09. V0111 and V0112 only.
    pub fn request_save(&mut self) -> Result<(), ViaError>;

    /// 0x0C: the answer must be 16. 0x0D: the answer must be 512.
    pub fn macro_count(&mut self) -> Result<(), ViaError>;
    pub fn macro_buffer_size(&mut self) -> Result<(), ViaError>;
    /// 0x0E. `offset + size <= 512`, size 1-28. V0111 and V0112 only.
    pub fn macro_read(&mut self, offset: u16, size: u8) -> Result<Vec<u8>, ViaError>;

    // 0x0F, in its three forms. Visible to `ops::write_macros` only.
    pub(super) fn macro_begin(&mut self) -> Result<(), ViaError>;                                     // 0F 01 FF 01 FF
    pub(super) fn macro_data(&mut self, offset: u16, data: &[u8; DATA_MAX]) -> Result<(), ViaError>;  // offset + 28 <= 512
    pub(super) fn macro_commit(&mut self) -> Result<(), ViaError>;                                    // 0F 01 FF 01 00
}
```

`may_change` per command: `0x01` bit 2; `0x02` bits 1–31; `0x08` bits 3–4 (channel form) or 2–3 (old forms); `0x0C` and `0x11` bit 1; `0x0D` bits 1–2; `0x0E` and `0x12` bits 4 … 3 + size; `0x14` bits 4–5; all others 0.

### 7.10 Operations

```rust
#[derive(Clone, Debug, PartialEq)]
pub enum ViaProgress {
    /// Exchanges done out of the total for this operation.
    Steps { done: u32, total: u32 },
    /// A 0x09 was acknowledged; the save is expected after this long.
    WaitingForSave(Duration),
}

/// What an operation needs from its caller.
pub struct ViaHooks<'a> {
    pub progress: &'a mut dyn FnMut(ViaProgress),
    /// Checked between keys and between read packets. Never inside a macro write.
    pub cancel: &'a AtomicBool,
    /// Must store the backup durably before returning Ok. Called before the first key map write.
    pub save_keymap: &'a mut dyn FnMut(&Keymap, Dialect) -> Result<(), String>,
    /// The same for the macros, before a macro write.
    pub save_macros: &'a mut dyn FnMut(&MacroBuffer, Dialect) -> Result<(), String>,
}

/// One key to change.
pub struct KeyChange { pub at: KeyAddr, pub code: CheckedKeycode }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lighting { pub brightness: u8, pub effect: u8, pub speed: u8, pub speed_ambiguous: bool,
                      pub colour_index: u8, pub saturation: u8 }

pub fn detect<T: ViaTransport>(link: &mut ViaLink<T>) -> Result<Dialect, ViaError>;                    // 5.1
pub fn read_keymap<T: ViaTransport>(link: &mut ViaLink<T>, hooks: &mut ViaHooks) -> Result<Keymap, ViaError>;  // 5.2
/// 5.3. Reads and saves a backup first, then for each change: read, write, read back.
/// Returns the keys that were changed, with their old codes.
pub fn change_keys<T: ViaTransport>(link: &mut ViaLink<T>, hooks: &mut ViaHooks, changes: &[KeyChange])
    -> Result<Vec<(KeyAddr, Keycode)>, ViaError>;
/// 5.3 as a restore: the keys in which the keyboard differs from `backup`. Refuses another firmware version.
pub fn restore_keymap<T: ViaTransport>(link: &mut ViaLink<T>, hooks: &mut ViaHooks, backup: &Keymap,
    backup_firmware: Firmware, ok: Confirmed) -> Result<Vec<(KeyAddr, Keycode)>, ViaError>;
pub fn read_lighting<T: ViaTransport>(link: &mut ViaLink<T>) -> Result<Lighting, ViaError>;            // 5.4
pub fn set_lighting<T: ViaTransport>(link: &mut ViaLink<T>, value: LightingValue) -> Result<(), ViaError>;  // 5.5
/// 5.6 steps 1-2. Step 3 (the proof through the screen interface) is the caller's: it has the other link.
pub fn save_lighting<T: ViaTransport>(link: &mut ViaLink<T>, hooks: &mut ViaHooks) -> Result<(), ViaError>;
pub fn read_macros<T: ViaTransport>(link: &mut ViaLink<T>, hooks: &mut ViaHooks) -> Result<MacroBuffer, ViaError>;  // 5.7
pub fn write_macros<T: ViaTransport>(link: &mut ViaLink<T>, hooks: &mut ViaHooks, image: &MacroBuffer,
    ok: Confirmed) -> Result<(), ViaError>;                                                             // 5.8
pub fn read_matrix<T: ViaTransport>(link: &mut ViaLink<T>) -> Result<MatrixState, ViaError>;           // 5.10, one poll
```

The knob (5.9) is `change_keys` with `KeyAddr::knob(layer, turn)`.

`write_macros` in outline:

```rust
pub fn write_macros<T: ViaTransport>(link: &mut ViaLink<T>, hooks: &mut ViaHooks, image: &MacroBuffer,
    _ok: Confirmed) -> Result<(), ViaError>
{
    let dialect = detect(link)?;
    require(dialect.firmware, Op::WriteMacros)?;                // section 5.0
    let before = read_macros(link, hooks)?;
    (hooks.save_macros)(&before, dialect).map_err(UsbError::Backup)?;
    link.macro_begin()?;
    let mut started = false;
    let result = (|| {
        for (offset, data) in image.chunks() {                  // the first one is offset 0
            link.macro_data(offset, &data)?;
            started = true;
        }
        link.macro_commit()
    })();
    if let Err(e) = result {
        return Err(if started { ViaError::MacroSessionBroken } else { e });   // keep `e` for the log
    }
    let after = read_macros(link, hooks)?;
    if after != *image {
        return Err(UsbError::Mismatch { what: "macro buffer", expected: image.0.to_vec(), got: after.0.to_vec() }.into());
    }
    Ok(())
}
```

`MacroSessionBroken` must outlive the link: the worker remembers it and refuses macro writes until the device has disappeared from the device list and come back.

### 7.11 Background thread and the GUI

VIA jobs run on the **same worker thread** as the screen jobs (section 2.5, rule 7), one job at a time, each opening the interface it needs, draining, running and closing. That needs the additive change to `worker.rs` listed in section 11 (`Job::Via`, `Event::Via`, a second opener). The VIA job and event types live in `via/`:

```rust
pub enum ViaJob {
    Detect,
    ReadKeymap,
    ChangeKeys(Vec<KeyChange>),
    RestoreKeymap { backup: Keymap, firmware: Firmware, ok: Confirmed },
    ReadLighting,
    SetLighting(LightingValue),
    /// 0x09, the wait, then the config record read through the screen interface as the proof.
    SaveLighting,
    ReadMacros,
    WriteMacros(Box<MacroBuffer>, Confirmed),
    /// Polls 0x02 until cancelled, sending an event per change.
    WatchMatrix,
}

pub enum ViaEvent {
    Progress(ViaProgress),
    Detected(Dialect),
    Keymap(Box<Keymap>),
    KeysChanged(Vec<(KeyAddr, Keycode)>),
    Lighting(Lighting),
    Saved { proven: bool },
    Macros(Box<MacroBuffer>),
    Matrix(MatrixState),
    Done,
    Failed(ViaError),
}
```

- The backup hooks write `keymap-backup-…json` and `macros-backup-…json` into the worker's `backup_dir` with the write-to-temporary-then-rename pattern of `project::write_atomically`, as the config backups do.
- `Confirmed::by_user()` is created only in the GUI's confirm handler, as today. The dialog text for a key code comes from `Risk::NeedsConfirmation`.
- While a job of either kind runs, everything else that would submit a job is disabled. `WatchMatrix` is a job like any other: it ends when cancelled.
- A new GUI section (for example `Keys`) is the GUI porter's decision; nothing here depends on it.

### 7.12 The mock keyboard

`MockVia` implements `ViaTransport` and models the firmware as section 4 describes it, **including the deviations**, with the firmware version as a parameter, so every operation and every refusal can be tested without hardware.

```rust
pub struct MockVia {
    pub firmware: Firmware,              // V0104, V0111 or V0112; `Other` behaves as V0112 (tests of the gate)
    pub ram_cfg: [u8; 64],               // the config record's RAM copy
    pub stored_cfg: [u8; 64],            // the newest stored record
    pub layers: [[u8; LAYER_BYTES]; 4],  // RAM key map
    pub layer_logs: [FlashLog; 4],       // sectors 0x84000 .. 0x87000, 240-byte records, limit 3600
    pub macro_stage: Vec<u8>,            // 512 bytes
    pub macro_counter: u16,              // V0104's running position
    pub macro_log: FlashLog,             // sector 0x8A000, 512-byte records, limit 3328
    pub matrix: [u8; 30],
    pub knob_reported: bool,             // the "clear after one report" flag
    pub polling: bool,                   // set by the first 0x01
    pub buffer: [u8; PACKET_LEN],        // the firmware's packet buffer: what a reply is sent from
    pub save_due: Option<Duration>,      // counts down in `pause`; at zero: stored_cfg = ram_cfg
    pub config_saves: usize,
    pub effect_restarts: usize,
    pub written: Vec<[u8; PACKET_LEN]>,  // every packet received
    pub pauses: Vec<Duration>,
    pub violations: Vec<String>,
    replies: std::collections::VecDeque<Vec<u8>>,
    faults: Vec<(usize, ViaFault)>,      // by index of the packet written
}

/// One 4 KB sector used as an append log. Programming ANDs into `sector`; erasing fills it with FF.
pub struct FlashLog { pub sector: Vec<u8>, pub position: usize, pub record: usize, pub limit: usize,
                      pub programs: usize, pub erases: usize }

pub enum ViaFault {
    NoReply,               // execute the command, send nothing
    Garbage(Vec<u8>),      // reply with these bytes
    WriteError,            // the write itself fails
    DropWrite,             // echo a 0x05 / 0x07 / 0x0F without carrying it out
    SetProtocol(u8),       // before this packet, cfg[49] changes, as the mode key or a config write would do
    Matrix(u8, u8, bool),  // before this packet, a key goes down or up
    Knob(Turn),            // before this packet, one knob step
}
```

Behaviour per packet (`b` = the 32 bytes, copied into `buffer`; the reply is `buffer` after the handler):

| `b[0]` | Model (V0111, V0112) | V0104 differs |
|---|---|---|
| `01` | `buffer[2] = ram_cfg[49]`; `polling = true` | `buffer[2] = 9` |
| `02` | `buffer[1] = 4`; `buffer[2..32] = matrix`; if a knob bit was set: clear bits 0–1 of `matrix[15]` after the copy | `buffer[1] = 3` |
| `05`, `13` | `t = 2 × (b[1] × 120 + b[2] × 15 + b[3])`; if `t <= 959`: layer `t / 240`, position `((b[2] × 15 + b[3]) & 127) × 2`; store `b[4..6]` in that layer's RAM array (a position of 240 or more goes into the next array, or is a violation behind layer 3); append the layer to its log. `13` adds a violation | `13`: "not implemented" |
| `07` | section 4.13, both forms, with every clamp and every missing check; `effect_restarts += 1` when the effect changed | old IDs only; `83` writes `AA EF` into `buffer[2..4]`; **every** `07` saves: `stored_cfg = ram_cfg`, `config_saves += 1` |
| `08` | section 4.12, both forms | constants `FF 00`, `12 00`, `02 00`, `AA EF` |
| `09` | `save_due = Some(3 s)` | "not implemented" |
| `0C`, `0D`, `11` | `buffer[1] = 0x10`; `buffer[1..3] = 02 00`; `buffer[1] = 4` | same |
| `0E` | offset `<= 511`: copy `b[3]` bytes from the log's newest record (bytes behind the record come from the sector) to `buffer[4..]`; a size above 28 is a violation | the `qwertyuip` stub |
| `0F` | section 4.19 exactly: marker, size rule, slot advance at offset 0, commit. A copy that reads beyond the packet or writes beyond the staging buffer is a violation; a commit onto a used record ANDs | appends 28 bytes at `macro_counter`; commit programs `min(macro_counter, 512)` bytes; a counter above 512 is a violation |
| `10` | nothing; add a violation (the host never sends it) | same |
| `12` | offset `<= 959`: copy `b[3]` bytes from the layer's newest record, running on in that layer's sector; a size above 28 is a violation | same |
| `14` | if `ram_cfg[49] == 11`: 2 bytes from the layer's newest record at 210 or 212 (layer bytes other than 1–3 read layer 0) | "not implemented" |
| `15` | if `ram_cfg[49] == 11` and `b[1] <= 3`: store at 210 or 212 in RAM, append the layer | "not implemented" |
| other | `buffer[0] = 1`, `buffer[2] = 9`; add a violation | same; this includes `09`, `13`, `14`, `15` |

Also modelled: a write while a reply is unread is a violation; `pause(d)` records `d`, returns at once, and counts `save_due` down; the append of a log record is `position += record; if position > limit { erase; position = 0 }; program`. A fresh mock starts with factory key maps (Fn layer patched for its `cfg[49]`), an all-zero macro record, and `ram_cfg == stored_cfg`.

For tests that combine both interfaces (the proof step of 5.6), the mock can be built around the screen mock's `ram` and `record` fields (`usb-comms.md` section 7.11), so a save through VIA becomes visible to a screen-interface read and a screen-interface config write replaces `ram_cfg`.

## 8. Test plan

### 8.1 Golden packets (unit tests, exact bytes)

Each typed method of `ViaLink` must write exactly these 32 bytes: the bytes shown, then zeros. All were produced by the handler model (section 4); G1 matches the bytes sent on hardware.

| ID | Method call | Packet |
|---|---|---|
| G1 | `protocol_version()` | `01` |
| G2 | `matrix_state()` | `02 03` |
| G3 | `layer_count()` | `11` |
| G4 | `macro_count()` | `0C` |
| G5 | `macro_buffer_size()` | `0D` |
| G6 | `keymap_read(0, 0, 28)` | `12 00 00 1C` |
| G7 | `keymap_read(0, 224, 16)` | `12 00 E0 10` |
| G8 | `keymap_read(1, 56, 28)` | `12 01 28 1C` |
| G9 | `keymap_read(3, 224, 16)` | `12 03 B0 10` |
| G10 | `keymap_read(0, 90, 2)` (one key, index 45) | `12 00 5A 02` |
| G11 | `keymap_read(3, 238, 2)` (the last key) | `12 03 BE 02` |
| G12 | `set_keycode((0,3,0), 0x00E0)` | `05 00 03 00 00 E0` |
| G13 | `set_keycode((1,7,1), 0x00A9)` | `05 01 07 01 00 A9` |
| G14 | `knob_read(0, Anticlockwise)` | `14 00 00 00 FF FF` |
| G15 | `knob_read(3, Clockwise)` | `14 03 00 01 FF FF` |
| G16 | `knob_write(0, Clockwise, 0x00A9)` | `15 00 00 01 00 A9` |
| G17–G20 | `lighting_get(…)`, channel form: brightness, effect, speed, colour | `08 03 01 FF FF`, `08 03 02 FF FF`, `08 03 03 FF FF`, `08 03 04 FF FF` |
| G21–G24 | the same, old form | `08 80 FF FF`, `08 81 FF FF`, `08 82 FF FF`, `08 83 FF FF` |
| G25 | `lighting_set(Brightness(5))`, channel | `07 03 01 05` |
| G26 | `lighting_set(Effect(4))`, channel | `07 03 02 04` |
| G27 | `lighting_set(Speed(1))`, channel | `07 03 03 03` |
| G28 | `lighting_set(Colour { index: 5, saturation: 255 })`, channel | `07 03 04 05 FF` |
| G29 | `lighting_set(Brightness(5))`, old | `07 80 28` |
| G30 | `lighting_set(Effect(4))`, old | `07 81 04` |
| G31 | `lighting_set(Speed(1))`, old | `07 82 02` |
| G32 | `lighting_set(Colour { index: 5, saturation: 255 })`, old | `07 83 05 FF` |
| G33 | `request_save()` | `09` |
| G34 | `macro_read(0, 28)` | `0E 00 00 1C` |
| G35 | `macro_read(476, 28)` | `0E 01 DC 1C` |
| G36 | `macro_read(504, 8)` | `0E 01 F8 08` |
| G37 | `macro_begin()` | `0F 01 FF 01 FF` |
| G38 | `macro_data(0, [68 69 00 01 01 28, 22 × 00])` | `0F 00 00 1C 68 69 00 01 01 28` |
| G39 | `macro_data(476, [28 × 00])` | `0F 01 DC 1C` |
| G40 | `macro_data(484, [28 × 00])` | `0F 01 E4 1C` |
| G41 | `macro_commit()` | `0F 01 FF 01` |

`HidapiViaTransport` framing (tested with a stand-in for the device handle): for G1 the bytes handed to the HID layer are `00 01`, then 31 × `00`: 33 bytes.

Further unit tests:

- `check_reply`: G1 with `01 00 0B …` → ok, byte 2 = 11; G1 with `01 00 09 …` → ok (a real version 9, not "unhandled"); G12 echoed → ok; G12 answered `01 00 09 00 00 E0 …` → `Unhandled`; G6 answered with data in bytes 4–31 → ok; G6 answered with byte 1 changed → `BadReply`; a 31-byte and a 33-byte report → `BadReply`; G3 answered `11 05` → ok from `check_reply`, then `OutOfRange` from `layer_count`.
- Markers: G17 answered `08 03 01 08 00` → `Brightness(8)`; answered unchanged → `NotAnswered`; G20 answered `08 03 04 2A E1` → `Colour { index: 42, saturation: 225 }`; G23 answered `08 82 03 00` → speed 0 with `speed_ambiguous`; G14 answered `14 00 00 00 FF FF` → `NotAnswered`.
- `KeyAddr`: `(0,3,0)` → index 45, offset 90; `(1,3,6)` → global 171, offset 342; `(0,7,0)` and `(0,7,1)` → index 105 and 106, offsets 210 and 212; `(3,7,14)` → global 479, offset 958; `new(4,0,0)`, `new(0,8,0)`, `new(0,0,15)` are refused.
- `Keycode`: `canonical` maps 0x7F0A → 0x5F8A, 0x7820 → 0x5CC2, 0x7C13 → 0x5C14, 0x7702 → 0x5F12, 0x5221 → 0x5101, and leaves them alone on V0104; `risk` is `NeedsConfirmation` for 0x5F8A, 0x7F0A, 0x5C00, 0x7C00, 0x5F80–0x5F83, 0x5F88, 0x5F8B, `DoesNothing` for 0x7700, 0x7013, 0x5800 and 0x1234, `Refused` for 0xFFFF, `None` for 0x0004, 0x00A9, 0x5CC3 and 0x5F12; on V0104 `NeedsConfirmation` for everything from 0x5C00 up.
- Lighting conversions: every row of the speed table in section 4.11, both forms; old-form brightness 0–9 ↔ 0, 8, … 72; `check` refuses `Brightness(10)`, `Effect(19)`, `Speed(5)`, `Colour { index: 9, .. }`, `Speed(4)` in the old form and any `Colour` on V0104.
- `MatrixState` from the replies of section 4.3: A, Enter, and the clockwise step.
- `MacroBuffer::chunks`: 19 chunks; offsets 0, 28, … 476, 484; all 28 bytes; chunk 18 equals image bytes 484–511. `from_macros` refuses 512 bytes of content and an image starting `FF FF FF FF`. `macros()` of the example image gives `68 69` and `01 01 28`.
- `Keymap` hex round trip; `diff` of two maps that differ in one key.

### 8.2 Operations against the mock

For every operation the success case checks the mock's final state, the exact sequence of command bytes in `written`, and `violations.is_empty()`. Unless a row says otherwise the mock is V0112 with `cfg[49]` = 11.

| Operation | Success case | Failure and deviation cases |
|---|---|---|
| Detect | `Dialect { V0112, 11 }`; one packet | `cfg[49]` = 9 → old form, no knob commands. `cfg[49]` = `FF` → channel form, `needs_repair`. V0104 → 9, `OldV0104`. `NoReply` → error, link stopped, a second call returns `Stopped` and writes nothing. Stale reports before the start are drained |
| Read key map | 38 packets: `01`, `11`, 36 × `12`; equals the mock's layers; no `12` crosses a layer and none is larger than 28 (the mock would add a violation) | A layer log left blank → reported, and `change_keys` then refuses. `NoReply` at packet 20 → exactly 21 packets written. A `Garbage` reply with a wrong echo byte → `BadReply` |
| Change keys | Backup hook called before the first `05`; per key the sequence `12 05 12`; RAM layer and newest log record both hold the code; `programs` of that layer rose by one | Same code as before → no `05` at all. `DropWrite` on the `05` → `Mismatch`, no second `05`. Backup hook fails → `Backup`, no `05`. Index 104 → refused. 0xFFFF → refused. 0x5F8A without `Confirmed` → `Keycode` error, nothing written; with it → written. 17 changes on one layer → `erases == 1` and the key map is still intact. `Firmware::Other(0x0105)` → `Firmware` error before any `05` |
| Restore key map | Only the differing keys are written | Backup from V0104 onto V0112 → refused |
| Knob | `change_keys` at (7,1) of layer 0 → the mock's knob entry changed; `knob_read` returns it | `cfg[49]` = 9: `knob_read` → `Mode` error and nothing written; with `SetProtocol(9)` injected after detect → `NotAnswered`. V0104: `knob_read` refused by the gate |
| Read lighting | Five packets; values equal `ram_cfg` in record units, in both forms | `SetProtocol(9)` after detect → `NotAnswered` on the first `08`. V0104 → refused by the gate. `ram_cfg[1]` = 40 → `OutOfRange`. Old form with `ram_cfg[3]` = 0 and 1 → both read as speed 0, ambiguous |
| Set lighting | `07` then `08`; `ram_cfg` changed; `stored_cfg` unchanged; `config_saves == 0`; effect change → `effect_restarts == 1` | `DropWrite` → `Mismatch`. Channel-form `Brightness(9)` → stored 9. `Colour { index: 9 }` → `Invalid`, nothing written. Old form `Speed(4)` → `Invalid`. V0104: `Brightness` → one `07`, no `08`, `config_saves == 1`; `Colour` → refused |
| Save | `09`, a pause of 4 s, then `stored_cfg == ram_cfg`, `config_saves == 1` | Two saves in a row → two records. V0104 → refused by the gate, nothing written |
| Read macros | 22 packets; equals the newest record | V0104 → refused by the gate |
| Write macros | Sequence `01`, `0C`, `0D`, 19 × `0E`, `0F` marker, 19 × `0F` data, `0F` commit, 19 × `0E`; newest record equals the image; `macro_log.programs` rose by one; exactly one data packet with offset 0; every data packet has `1C` in byte 3 | `NoReply` on the data packet at offset 56 → `MacroSessionBroken`, no commit written, and a second `write_macros` is refused. `DropWrite` on the commit → `Mismatch` after the read-back. Seven writes in a row → `erases == 1`, record still correct. V0104 → refused before the marker. A direct call of the mock with size `0A` at offset 300 → the mock reports the overrun (this pins the size rule in the mock itself) |
| Matrix | `Matrix(3, 1, true)` → A down; `Knob(Clockwise)` → one reply with the bit, the next without | V0104 → byte 1 = `03` accepted |
| Gate | For `Firmware::Other(0x0105)`: detect, read key map and matrix work; every other operation returns `Firmware` and writes nothing | – |
| Worker | VIA and screen jobs submitted together run one after the other, never interleaved | – |

One property test over all operations with random fault positions: after any single `NoReply`, `written.len()` is exactly the faulted index + 1; no packet with a first byte outside the fourteen commands is ever written; no `0E` / `12` has a size above 28; no `0F` data packet has a size other than 28.

### 8.3 Manual hardware checklist

In this order: harmless first. **Every step is untested** except where marked. Each step from 10 on changes the keyboard and needs the user's go-ahead at that moment. Stop at the first surprise. The keyboard is V0112 with `cfg[49]` = `0B` unless stated.

1. **Nothing sent.** `cargo test` passes. Print the packets each operation writes to the mock and compare with section 8.1.
2. **Enumerate only.** List devices without opening one: exactly one entry with usage page 0xFF60, usage 0x61, interface 1, release number 0x0112.
3. **`0x01`.** Expect `01 00 0B`, then 29 × `00`. (Done with `via_version.py` [HW]; untested through this crate. On Windows and macOS this is where [VERIFY 1–3] are settled.) Repeat 100 times and note the round-trip time [VERIFY 5].
4. **`0x11`, `0x0C`, `0x0D`.** Expect `11 04`, `0C 10`, `0D 02 00`.
5. **`0x08`, all four values.** Compare with bytes 1, 2, 3, 9 and 47 of the config record read through the screen interface in the same minute. Settles the marker bytes [VERIFY 7].
6. **`0x12`, the whole key map.** Save the backup. Compare with section 4.4: layer 0, the Fn layer in one of the two numberings, index 104 = 0x5F8B, indices 105 and 106.
7. **`0x14`**, both directions on layer 0: equal to the key map entries at offsets 210 and 212.
8. **`0x0E`, the whole macro buffer.** Save the backup.
9. **`0x02`.** Poll while pressing A, then Enter, turning the knob one step each way, and moving the slide switch. Settles [VERIFY 8].
10. **`0x07` brightness**, to another level and back to the original. Watch the keys; read back with `0x08`; read the config record through the screen interface (expected: unchanged, since nothing was saved). Then effect and speed the same way. Settles part of [VERIFY 9].
11. **`0x07` colour**: one palette index, then put bytes 6–9 and 47 back with a screen-interface config write from the backup. Note what the keys show [VERIFY 9].
12. **`0x09`** after one brightness change: wait 4 s, read the record through the screen interface, expect the new level. Change back and save again. Settles [VERIFY 6].
13. **`0x05` on an unused layer**: one key on layer 3, read back, restore, read back. Then replug and read again.
14. **`0x05` on layer 0**: Caps Lock to Left Ctrl, try the key, restore.
15. **Knob through `0x05`**: swap the two directions on layer 0, turn the knob, restore. Optionally the same through `0x15`.
16. **`0x0F`, last.** Only with explicit approval. First write back exactly the buffer read in step 8 and compare; then a small macro, put its key code on a layer-3 key, try it, restore both. Settles [VERIFY 10] and [VERIFY 12] as far as it goes.
17. **The old form** (`cfg[49]` = 9) can be reached only with the mode-switch key, which factory-resets the keyboard, or with a screen-interface config write of byte 49. Not planned. If the user wants it tested: byte 49 = `09` through the screen interface, steps 3, 5, 10 and 12 in the old form, then byte 49 back to `0B`.
18. **Other firmware versions.** The spare keyboard runs V0105, which has not been analysed: steps 2, 3, 4, 6 and 9 only, and compare the answers with section 10. V0104 and V0111: nothing has been tested [VERIFY 13].

## 9. Open questions

### 9.1 Not determined

- Why `0x0F` subtracts 14 from sizes of 27 or less, and whether the VIA app's own macro editor works with this firmware (its last, short data packet would fall under that rule if the app behaves as assumed in section 4.19).
- What reply bytes 18–31 of `0x02` hold.
- What the colour command shows on the keys, and what the keyboard does with a colour index above 8 or a `cfg[3]` outside 0–4.
- The purpose of the byte `FF` in the macro player, the unit of a macro delay, and whether plain-text punctuation in a macro types anything.
- How long the flash writes of `0x05`, `0x15` and the `0x0F` commit take, and whether the keyboard scans keys meanwhile (the handler runs in the main loop, so probably not).
- What else the RAM flag set by `0x01` does besides switching the receive path.
- The 2.4 GHz path of the handler.
- Which of the two numberings the development keyboard's Fn layer holds.
- How the VIA app treats a keyboard that reports protocol 255, and whether its built-in definitions include this keyboard.
- V0104: the macro format, and the vendor code handlers beyond those an earlier pass read. V0105: everything (section 10.5).

### 9.2 To verify

1. **[VERIFY 1]** Report framing through `hidapi` on every platform: a 33-byte write with `00` first is accepted (and what count comes back); a read returns the 32 packet bytes. Proven only with a direct hidraw node on Linux.
2. **[VERIFY 2]** `hidapi` enumeration: usage page 0xFF60, usage 0x61, interface number 1 and release number 0x0112 are reported for the VIA interface (read from the crate source, not run).
3. **[VERIFY 3]** Windows and macOS in general: the interface opens without a driver or special permission.
4. **[VERIFY 4]** A narrower udev rule that covers interface 1.
5. **[VERIFY 5]** Round-trip times: of a plain command, and of `0x05`, `0x15` and the `0x0F` commit with and without a sector erase. The 5 s timeout is a guess.
6. **[VERIFY 6]** That a save follows `0x09` after about 3 s, and that 4 s is a sufficient wait.
7. **[VERIFY 7]** That the `FF` marker bytes in `0x08` and `0x14` requests are ignored by the firmware (from code) and come back replaced.
8. **[VERIFY 8]** The bit order of the matrix state, the knob bits in reply byte 17, and the slide switch bit.
9. **[VERIFY 9]** That brightness, speed and effect set through `0x07` show at once; what a colour set shows, with `cfg[5]` in both states.
10. **[VERIFY 10]** The macro encoding of section 4.15.
11. **[VERIFY 11]** Every command other than `0x01`, on hardware, in the order of section 8.3.
12. **[VERIFY 12]** That a macro write abandoned before its commit leaves the previous macros in place after a replug (derived from the log code, not traced end to end).
13. **[VERIFY 13]** Everything about V0104 and V0111 on hardware. V0111 is the same code as V0112; V0104 is not. V0105 is unknown.

## 10. Differences between firmware versions

Static analysis of the three firmware images on file (V0104, V0111, V0112), done on 2026-12-03 for this file. Nothing was sent to a keyboard.

### 10.1 Verdict and method

- **V0111 and V0112 handle VIA identically.** The whole VIA function (788 instructions) was compared by script with branch targets made relative: the only differences are the addresses of called routines and of three tables. The routines it relies on were compared the same way and match: the USB send, the timer that turns `0x09` into a save, the save itself, the macro player (513 instructions), the settings loader, the key processing and the knob decoder. The tables it uses (palette, level table, colour wheel, factory key maps, Fn-layer patch tables, factory config record) are byte-identical. The one difference found nearby is not in VIA code: the low-level flash driver is a different build, reached through a pointer one slot further on.
- **V0104 handles VIA differently.** Its dispatcher and every handler were read by hand. Seven commands behave differently and four do not exist.

Status words in the tables: **identical** = scripted instruction-for-instruction comparison with V0112, no difference; **read** = the instructions were read at the address given; **bytes** = found by searching the image for the same bytes; **not checked**.

Listing addresses (image loaded at 0x20000000) are given so that each cell can be checked.

### 10.2 Command by command

| Item | V0104 | V0111 | V0112 |
|---|---|---|---|
| Dispatcher | 0x2001A188 (read) | 0x2001B88C (identical) | 0x2001B638 |
| Bound on byte 0 | above **18** → not implemented (0x2001A230) (read) | above 21 (0x2001B930) (identical) | above 21 (0x2001B6DC) |
| Jump table | 0x2001ECCC, **19 entries** (read) | 0x20020B3C, 22 entries, same targets relative to the function (read) | 0x200208F0, 22 entries |
| Commands with a handler | `01 02 05 07 08 0C 0D 0E 0F 10 11 12` | those and `09 13 14 15` | as V0111 |
| "Not implemented" reply | byte 0 = `01`, byte 2 = `09` (0x2001A4F8) (read) | same (0x2001BDC4) (identical) | 0x2001BB70 |
| Reply: the buffer sent back, retried until the endpoint takes it | same (0x2001A2B8) (read) | identical (0x2001B9F0) | 0x2001B79C |
| Receive: copies as many bytes as arrived; length 0 or above 32 reuses the old buffer | same (0x2001A1B8–0x2001A224) (read) | identical | 0x2001B664–0x2001B6D0 |
| `01` | **byte 2 = constant 9** (0x2001A3E4) (read) | byte 2 = `cfg[49]` (0x2001BC9C) (identical) | 0x2001BA48 |
| `02` | **byte 1 = `03`**; the rest the same (0x2001A2F4) (read) | byte 1 = `04` (0x2001BD78) (identical) | 0x2001BB24 |
| `05` | same index maths, same limits (959, 3600), same sectors (0x2001A340) (read) | identical (0x2001BBD4) | 0x2001B980 |
| `07` | **old IDs only.** `80`, `81`, `82` as V0112's old form. **`83` stores nothing and writes `AA EF` into reply bytes 2–3.** **Every `07` packet, whatever byte 1 holds, sets the "save the config now" flag** (0x2001A280–0x2001A2B6; the save at 0x20019BD8–0x20019BFC) (read) | two forms chosen by `cfg[49]` (0x2001B980) (identical) | 0x2001B72C |
| `08` | **constants, the config is not read**: `80` → `FF 00`, `81` → `12 00`, `82` → `02 00`, `83` → `AA EF` (0x2001A3B8) (read) | identical (0x2001BC54) | 0x2001BA00 |
| `09` | **no handler** | identical (0x2001BA2C) | 0x2001B7D8 |
| `0C`, `0D`, `11` | `10`; `02 00`; `04` (0x2001A44C, 0x2001A4F0, 0x2001A3F8) (read) | identical | 0x2001B7EC, 0x2001B7F4, 0x2001B8B4 |
| `0E` | **stub**: if byte 2 = `00` and byte 3 = `1C`, bytes 4–14 become `71 77 65 72 74 79 75 69 70 0A 0A`; otherwise unchanged. Byte 1 is not read. No flash read (0x2001A454) (read) | reads the stored record (0x2001BA50) (identical) | 0x2001B7FC |
| `0F` | **different.** Offset 511 with byte 4 ≠ 0: zeroes a running position (the staging buffer is not cleared). Offset 0: advances the record position as V0112 does. Any offset but 511: copies **28 bytes** to staging at the running position and adds 28 to it; **the size byte is not read**, and nothing stops the position passing 512. Offset 511 with byte 4 = 0: programs min(position, 512) bytes (0x2001A48C) (read) | size rule and all else as V0112 (0x2001BA80; the −14 at 0x2001BACE) (identical) | 0x2001B82C; the −14 at 0x2001B87A |
| `10` | reply only (read) | identical | reply only |
| `12` | same code, same bounds, size not limited (0x2001A400) (read) | identical (0x2001BB10) | 0x2001B8BC |
| `13` | **no handler** | copy of `05` (0x2001BB5C) (identical) | 0x2001B908 |
| `14`, `15` | **no handler** | need `cfg[49]` = 11 (0x2001BCB4, 0x2001BD00) (identical) | 0x2001BA60, 0x2001BAAC |

Consequences for V0104:

- Lighting can be set (brightness, effect, speed) but not read back through VIA, and each set is a flash write.
- There is no channel form, no save command, no colour command that does anything.
- Macros can be written, in V0104's own sequential way, but not read back. This file does not write macros on V0104.
- The key map commands `05` and `12` are the same as in V0112, so reading and changing keys, the knob included, works the same way. The key *codes* differ (10.3).

### 10.3 Other differences that matter to a VIA implementation

| Item | V0104 | V0111 | V0112 |
|---|---|---|---|
| Interface 1 report descriptor | same 34 bytes (0x2001DBB4) (bytes) | same (0x2001F624) (bytes) | 0x2001F3D8 |
| Configuration descriptor, 123 bytes | same (bytes) | same (bytes) | – |
| `bcdDevice` in the device descriptor | 0x0104 | 0x0111 | 0x0112 |
| Factory config record | byte 49 = `00`, with no meaning; the rest equal (bytes) | equal (bytes) | byte 49 = `0B` |
| Key numbering the key processing accepts | **the older numbering only**: the constants of the protocol-11 range tests do not occur in the disassembly (searched; the routine was not read in full) | both (identical) | both |
| Factory Fn layer | stored complete in the image, in the older numbering; **no patch tables** (bytes: neither table found) | patched at start-up from two tables (identical, tables equal) | section 4.4 |
| Slide switch code at index 104 | **0x5F8D** (bytes) | 0x5F8B | 0x5F8B |
| Vendor codes | **a different list from 0x5F85 on.** Names from the vendor's older VIA file, in order from 0x5F80: 2.4G MODE, Bluetooth 1–3, LOCK WIN KEY, DESKTOP LIGHT LOW, DESKTOP LIGHT HIGH, LED LOGO MODE, LED LOGO COLOUR, OLED SET DOWN, KEY SCAN DELAY (0x5F8A), OLED POWER SET (0x5F8B). The key processing passes 0x5F80–0x5F95. There is no "VIA V2 V3" code. Handlers: partly read in an earlier pass, **not checked** here | as V0112 (the table has the same entries; two 10 µs delay calls sit in different handlers) | section 4.4 |
| Factory Fn combinations that differ | `[` saturation up and `]` saturation down (the reverse of V0112); PgUp 0x5F87, PgDn 0x5F88, Enter 0x5F89, H 0x5F8A, X 0x5F8B; nothing special on Right Shift (bytes) | as V0112 | section 4.4 |
| Key map storage | sectors 0x84000–0x87000, 240-byte records (read, in `05` and `12`) | identical | same |
| Macro storage | sector 0x8A000, 512-byte record positions, same advance rule (read) | identical | same |
| Macro player | **different code** (0x20012F94); reloads 512 bytes from the same flash record. Format **not checked** | identical (0x2001411C) | 0x20013EF4 |
| Matrix state: two bytes per row, knob bits in byte 15 | same pattern (0x2001CBBC–0x2001CBE4, 0x2000FB08, 0x2000FBDC) (read, not in full) | identical | section 4.3 |
| Palette, level table, colour wheel | same bytes present; V0104's VIA code does not use the palette (bytes) | same (bytes) | section 4.11 |
| USB send, flash read and program wrappers | same code (aligned comparison: only addresses differ) | same; the flash driver pointer slot differs | – |

A key map is therefore **not portable between V0104 and the later versions**: 0x5F8A is the harmless scan-mode key on V0104 and the factory-resetting mode switch on V0111 and V0112; 0x5F8B is the screen on/off key on V0104 and the slide switch's code later.

### 10.4 How an implementation finds the version, and what it does with it

1. **`bcdDevice` of the USB device descriptor**, read from the device list before anything is opened (hidapi `release_number()`, `Found::firmware_version`). This is the running firmware [CODE: the three images differ in exactly this field]. Primary source.
2. **Bytes 28–29 of the device block**, read through the screen interface (`0x03` there, `usb-comms.md` section 4.6): `04 01`, `11 01` or `12 01`. They name the firmware that last set up the settings, usually the running one. Use as a cross-check; if it disagrees with 1, trust 1 and tell the user.
3. **The answer to `0x01`** does not identify the version: V0104 always says 9, and V0111 / V0112 say 9 too after the mode key. It is a consistency check only: V0104 must say 9.

Never identify a version by trying commands.

What the implementation does with it is the table of section 5.0. In terms of code (section 7.4):

| | V0104 | V0111, V0112 | anything else |
|---|---|---|---|
| Commands that may be sent | `01 02 05 07 0C 0D 11 12` | all fourteen (`14`, `15` only with protocol 11) | `01 02 0C 0D 11 12` |
| Lighting form | old IDs; `07` once per user action; no `08`, no `09`, no colour | by the protocol answer | none |
| Key codes | older numbering only; confirmation for every code from 0x5C00 up; slide switch code 0x5F8D | section 4.4 | not written |
| `0x02` reply byte 1 | `03` | `04` | either |
| Macros | not read, not written | sections 5.7, 5.8 | not touched |

### 10.5 Versions that were not analysed

**A fourth version, V0105, exists**: it is on the project's spare keyboard. No image of it is on file and nothing about it has been analysed. By its number it probably sits closer to V0104 than to V0111; that is an inference from the number and nothing else.

There may be other versions. An implementation must therefore read the version first and treat **every version outside 0x0104, 0x0111 and 0x0112 as unverified**: only the read-only commands that all three analysed versions implement with the same code (`01`, `02`, `0C`, `0D`, `11`, `12`), no writes of any kind, until its behaviour is known. That these six behave the same on an unanalysed version is itself an assumption [ASSUMED]; they are also the first commands any VIA host sends. The way to lift the restriction is to obtain the image and compare it as in 10.1, not to experiment on the keyboard.

### 10.6 Not checked

- V0104: the macro player and its format; the vendor and lighting key handlers; the key processing as a whole (only searched for constants); the interrupt-side receive routine; the timer routine.
- V0111: the vendor key handlers beyond the aligned comparison that showed the two moved delay calls.
- All versions: the 2.4 GHz path, and everything on hardware except `0x01` on V0112.

## 11. Suggested changes to `usb-comms.md`

None is required for the layout above: the VIA code sits in `src/usb/via/` and uses the screen code's types without changing them. These would help:

1. **Section 7.10 (worker): the one addition the VIA layer needs.** Add `Job::Via(via::ViaJob)` and `Event::Via(via::ViaEvent)`, and give `Worker::spawn` a second opener for interface 1, so that VIA jobs run on the same thread as the screen jobs and never beside them. For `SaveLighting` the worker opens both interfaces of the same keyboard, one after the other.
2. **Section 2.5, rule 6**: say that "one program at a time" also holds between the two interfaces: no VIA exchange during a screen-flash operation, since the keyboard answers nothing during an erase.
3. **Section 1.1, "Out of scope"**: point to this file for interface 1.
4. **Section 7.7 and [VERIFY 1]**: the `hidapi` `windows-native` backend returns 0 from `write` when the write completes at once [CODE: crate source]. The check `n == REQUEST_LEN` in `HidapiTransport::write` would then fail on Windows. (The bundled C backend, which `Cargo.toml` selects today outside Linux, returns the system's count.)
5. **Section 4.4**, the note "the record can lag behind the keyboard": add that VIA's `0x07` changes the RAM copy without saving, and that a config write discards such values. Row 9: after a VIA colour command the byte holds a palette index 0–8 with bytes 6–8 from the palette, not a wheel position, so a GUI should take the colour from bytes 6–8. Row 49: V0104 has no such byte.
6. **Section 7.7, `find`**: take usage page, usage and interface number as arguments, so one function serves both interfaces. Optional; `via/transport.rs` can carry its own copy.
7. **Section 9.1** already says that V0105 exists and that unknown versions get reads only. Two additions: the VIA interface is where versions are known to differ (V0104, section 10 here), so "the same handlers in all three versions" holds for the screen interface only; and section 0 could point to that note.

## Sources

Reverse-engineering notes in `../firmware/docs/` (relative to this crate): `stock-config-vs-via.md` (the VIA analysis; section 6 has the per-command layouts, section 8 the version comparison made for this file), `stock-vendor-keycodes.md` (key codes), `stock-config-bytes.md` (config record, saving, factory reset), `stock-input-map.md` (matrix, key maps, knob), `stock-peripheral-map.md` section 1 (USB descriptors), `stock-commands-by-version.md` (how code is matched across versions), `logs/via-version-2026-12-03.log` and `logs/config-tail-fix-2026-12-03.log` (the two hardware exchanges).

Reference script that was run on the keyboard, in the project root: `via_version.py` (finds the interface by its report descriptor, writes report number 0 plus 32 bytes, reads 32 bytes). It is the only code that has talked to this interface.

Read for this file, beyond the notes: the VIA handler listings of all three images, the macro player, the USB send and receive routines and the timer routine of V0112, the vendor's two VIA definition files, and the `hidapi` 2.6.7 source. The scripts and listings are in the session scratch folder (`via_spec/`), which is not kept.
