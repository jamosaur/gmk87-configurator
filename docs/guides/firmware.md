---
layout: guide
title: Update the firmware
summary: See which firmware the keyboard runs and flash one of the vendor's builds.
order: 10
permalink: /guides/firmware/
---

The app carries three of the vendor's firmware builds: **V0104**, **V0111** and **V0112**.

> If a new firmware does not start, there is no way back over USB: the keyboard would need
> a hardware programmer. A transfer that fails or is cut off is different: the keyboard
> keeps the firmware it has.

## Before you start

- Close the VIA app and the vendor's programs.
- Keep the keyboard plugged in, and leave it alone until it has restarted.

## Steps

1. Open the **Firmware** tab.
2. Press **Ask the keyboard** to see which build it runs. This changes nothing.
3. Choose the build to flash.
4. Press **Flash…** and confirm with the mouse.

![The Firmware tab]({{ '/img/screens/firmware.png' | relative_url }})

It should take under a minute. Meanwhile the keys, the lights and the screen stop. Do not
unplug the keyboard, press its keys or turn its knob. It restarts by itself when it is done.

Once it has begun, a flash cannot be stopped from the app.

## What is kept

The lighting, the key map, the macros and the screen's images are stored apart from the
firmware, and a flash does not touch them.

## If the keyboard does not come back

Give it a moment, then press **Refresh** on the Home tab. If it stays away, unplug it and
plug it in again.
