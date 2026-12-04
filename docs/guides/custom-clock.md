---
layout: guide
title: Draw your own clock face
summary: Edit every picture the clock is made of, or import your own.
order: 3
permalink: /guides/custom-clock/
---

The clock is not one picture. The keyboard stores 53 small ones and puts them together: a
background, the connection icons, the two indicators, the battery levels, the digits, the
colon, AM and PM, and the twelve months.

## The editor

Open the **Clock** tab and choose **Custom**, or press **Edit a copy** on a preset or theme
to start from it.

- **Left:** every picture, in groups. Click one to edit it.
- **Middle:** the canvas, with Pencil, Eraser, Line, Poly, Text, Move, Pick and Fill, and
  layers with a blend mode and opacity.
- **Right:** the whole clock as the keyboard will draw it, and the drawing colour.

## Use pictures made elsewhere

**Export PNG…** saves the chosen picture, and **Import PNG…** replaces it. The PNG must be
the picture's own size, which is shown beside its group (the background is 240 × 135).

## Save your work

**Save** and **Save As…** keep the whole face, layers included, in a `.gmk87clock` file that
**Open…** reads again. **Reset to defaults** brings back the artwork the keyboard came with.

## One rule to know

The keyboard has one picture per digit and draws it in all four places of the time. Each
digit picture carries its own piece of the background, so the background has to be the same
behind all four places. The same goes for the two date digits. When it is not, the app says
so in orange under the preview.

## Send it

Press **Send to keyboard**. It works as in
[Change the clock face]({{ '/guides/clock-faces/' | relative_url }}): about 10 seconds, and
it cannot be undone except by sending another face.
