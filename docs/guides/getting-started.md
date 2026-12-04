---
layout: guide
title: Getting started
summary: Install the app, plug the keyboard in and read what it has.
order: 1
permalink: /guides/getting-started/
---

## 1. Download

Get the file for your system from the [releases page]({{ site.repo }}/releases).

| System | File |
|---|---|
| Linux | `GMK87-configurator-…-x86_64.AppImage` |
| Windows | `GMK87-configurator-…-windows-x64.zip` |
| macOS | `GMK87-configurator-…-macos.dmg` |

## 2. Open it

**Linux.** Make the AppImage runnable, then start it:

```sh
chmod +x GMK87-configurator-*.AppImage
./GMK87-configurator-*.AppImage
```

**Windows.** Unzip the file and run `GMK87-configurator.exe`. The program is not signed, so
Windows may warn about it the first time: choose **More info**, then **Run anyway**.

**macOS.** Open the disk image and drag the app to Applications. It runs on Apple silicon and
Intel Macs. It has no Apple developer signature, so the first time macOS refuses to open it:
right-click the app and choose **Open**, or allow it under **System Settings > Privacy & Security**.

## 3. Connect the keyboard

1. Plug the keyboard in with its USB cable.
2. Set its mode switch to wired. It does not answer over Bluetooth or the 2.4 GHz dongle.
3. Close the VIA app and the vendor's own programs if they are open.
4. Start the app. The **Home** tab shows what was read: firmware, screen, lighting and keys.

![The Home tab]({{ '/img/screens/home.png' | relative_url }})

**Refresh** reads the keyboard again. Reading never changes anything on it.

## Linux: "Permission denied"

If Home says the keyboard could not be opened, your user has no access to its device. Save
these lines as `/etc/udev/rules.d/50-gmk87.rules` (as root):

```
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="320f", ATTRS{idProduct}=="5055", MODE="0666"
SUBSYSTEM=="usb", ATTRS{idVendor}=="320f", ATTRS{idProduct}=="5055", MODE="0666"
```

Then run `sudo udevadm control --reload`, unplug the keyboard and plug it in again.

## How the app treats your keyboard

- Reading changes nothing.
- Before anything is erased or written, the app asks, and says what will happen and how long it takes.
- The keyboard's settings are saved to a backup file before every write of them.
