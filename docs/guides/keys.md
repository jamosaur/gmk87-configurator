---
layout: guide
title: Remap keys and the knob
summary: Change what any key does on any layer, and what the knob does.
order: 7
permalink: /guides/keys/
---

Close the VIA app first: it uses the same interface of the keyboard.

## Steps

1. Open the **Keys** tab. It shows the key map as read from the keyboard.
2. Choose a layer. **Layer 0** is the normal one and **Layer 1** is the one the Fn key holds.
3. Click a key, or one of the knob's three: **Turn left**, **Press**, **Turn right**.
4. Choose what it should do from the groups on the right: letters, modifiers, media keys,
   mouse buttons, layers, lighting controls, macros and more.
5. Repeat for other keys. Each change is listed under **Changes to write**; **Undo** takes one
   back and **Discard** drops them all.
6. Press **Write to keyboard…** and confirm.

![The Keys tab]({{ '/img/screens/keys.png' | relative_url }})

The key map is saved to a backup file first. Then each key is written and read back, one at
a time. The keys work the new way straight away, and stay so when the keyboard is unplugged.

> Some changes can lock you out of things, such as leaving the base layer without an Fn key.
> The app warns about these and asks again before writing them.

## Go back

**Restore a backup…** opens a key map backup and lists the changes that put it back. Nothing
is written until you write them.

## Find a key that does not answer

**Test the keys** lights each key up as it is pressed and counts the knob's steps. The keys
still type into whatever program has the keyboard, so keep the app's window in front, and
stop the test with the mouse.
