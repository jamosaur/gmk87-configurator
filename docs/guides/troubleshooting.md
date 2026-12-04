---
layout: guide
title: Troubleshooting and backups
summary: What to do when the keyboard is not found, and where the backups are kept.
order: 12
permalink: /guides/troubleshooting/
---

## "No keyboard found"

Connect the keyboard with its USB cable, set its mode switch to wired, and press **Refresh**
on the Home tab. It does not answer over Bluetooth or the 2.4 GHz dongle.

If it is plugged in but in another mode, the app says it is connected but answers only in
wired USB mode: check the switch, unplug it and plug it in again.

## "Permission denied" on Linux

Your user needs access to the keyboard's device. See the udev rule in
[Getting started]({{ '/guides/getting-started/' | relative_url }}).

## More than one GMK87 connected

Unplug all but the one to set up, then press **Refresh**.

## Keys or Macros will not read

Close the VIA app and the vendor's programs: only one program can use that interface at a
time. Macros also need firmware V0111 or V0112.

## Part of the screen is white after an upload

The upload was cut short: the old content is erased and the new is only partly written.
Send it again.

## "The settings record reads as blank"

Nothing can be written until the keyboard has saved its settings once. Change a lighting
setting with the keyboard's own keys, then press **Refresh**.

## Where the backups are

The app saves the keyboard's settings before every write of them, and the key map and
macros before they are written. The files are in the `backups` folder here:

| System | Folder |
|---|---|
| Linux | `~/.local/share/gmk87-configurator/` |
| Windows | `%APPDATA%\gmk87-configurator\` |
| macOS | `~/Library/Application Support/gmk87-configurator/` |

Clock artwork, the startup animation and images cannot be read from the keyboard, so there
are no backups of those. The app carries the factory ones instead: see
[Put the factory content back]({{ '/guides/factory-defaults/' | relative_url }}).
