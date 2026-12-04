---
layout: guide
title: Write macros
summary: Type out the 16 macros and give them to keys.
order: 8
permalink: /guides/macros/
---

The keyboard holds 16 macros, M0 to M15, in 512 bytes between them. Macros need firmware
V0111 or V0112, and the VIA app has to be closed.

## Write them

1. Open the **Macros** tab. It shows the macros as read from the keyboard.
2. Type each macro on its line.
3. Press **Write to keyboard…** and confirm.

![The Macros tab]({{ '/img/screens/macros.png' | relative_url }})

All 16 are replaced by the ones on the page. The keyboard's macros are saved to a backup
file first, and after the write they are read back and compared.

## How a macro is written

Plain text is typed as it stands. Letters, digits and spaces are safe; press other
characters by key.

{% raw %}
| Write | To |
|---|---|
| `{Enter}` `{Tab}` `{F5}` | press a key and let it go |
| `{+LeftShift}` | hold a key down |
| `{-LeftShift}` | let it go again |
| `{250ms}` | wait |
| `{{` | type a `{` character |

For example, copy and then paste: `{+LeftCtrl}c{-LeftCtrl}{100ms}{+LeftCtrl}v{-LeftCtrl}`
{% endraw %}

## Give a macro to a key

On the **Keys** tab, choose a key and give it one from the **Macros** group. See
[Remap keys and the knob]({{ '/guides/keys/' | relative_url }}).

> Once a macro write has begun it cannot be stopped. If it is cut short, the keyboard keeps
> its old macros and takes no macro write until it has been unplugged and plugged in again.
