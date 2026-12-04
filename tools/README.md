# Tools

## Clock presets

The program embeds 50 clock faces (`PRESETS` in `src/presets.rs`). The first is the keyboard's
own artwork; the other 49 are blobs in `assets/clock-presets/ID.bin`, drawn by the Python
scripts here.

| Path | What it is |
| --- | --- |
| `clock_presets.py` | The drawing tools (`Theme`, `Pen`, `blob`, `main`) and the first twelve faces. |
| `clock_faces/batch_a.py` | Retro displays: nixie, vfd, handheld, bevel, eink, scope, cassette, arcade, teletext. |
| `clock_faces/batch_b.py` | Print and type: swiss, bauhaus, deco, gazette, chalk, typewriter, concrete, memphis, ink, riso. |
| `clock_faces/batch_c.py` | Scenery: aurora, deep, pines, dunes, sakura, cosmos, frost, magma, rain. |
| `clock_faces/batch_d.py` | Materials and interfaces: glass, hairline, carbon, candy, walnut, hazard, circuit, marquee, hud. |
| `regenerate_clock_presets.py` | Runs all five and compares their blobs with `assets/clock-presets`. |
| `fonts/` | The fonts the batches use, each with its licence file (`family-OFL.txt`, or `specialelite-LICENSE.txt`). |

Each batch is a module of its own and must stay one: several replace helpers of
`clock_presets.py` (`font`, `fit`) for their own process, so two batches cannot be loaded
together.

### Requirements

Python 3 with Pillow. The blobs in `assets/clock-presets` were made with Python 3.14 and
Pillow 12.3.0; another Pillow or FreeType may give slightly different pixels.

`clock_presets.py` and `batch_a.py` also use fonts installed on the machine, at the absolute
paths in their `FONTS` tables (Barlow Condensed, Fira Sans, JetBrains Mono, Red Hat Display,
Comfortaa, Montserrat, STIX Two Text, Liberation Sans). They are not in `fonts/`.

### Regenerate and check

From the crate's folder:

    python3 -I tools/regenerate_clock_presets.py [--update] [OUT_DIR]

It draws all 49 faces, the five scripts side by side (some seconds), and prints each `.bin`
that differs from, is missing from or is extra in `assets/clock-presets`, and each that
`src/presets.rs` does not embed. It exits with 0 when there is none. `--update` copies the
differing and missing blobs into `assets/clock-presets`. The blobs and pictures go to
`OUT_DIR/<script>/`, or to a temporary folder that is removed afterwards.

One script alone, to look at its pictures (`NAME-state0.png` .. `NAME-state2.png`,
`NAME-sheet.png`, and `NAME/` with the 53 pictures):

    python3 -I tools/clock_faces/batch_a.py OUT_DIR [NAME...]

### Add a face

1. In a batch module (or a new module beside them, added to `GENERATORS` in
   `regenerate_clock_presets.py`), write a `Theme` subclass with `name` (the id: lowercase
   letters and digits), `title` and `blurb`, and add it to that module's `THEMES`.
2. If it needs a new font, put the file and its licence in `fonts/` and name it in the
   module's `FONTS`. Remove a font and its licence when nothing names it any more.
3. Draw it and look: `python3 -I tools/clock_faces/batch_X.py OUT_DIR NAME`. The background
   must be the same behind all four time digits and behind both date digits.
4. `python3 -I tools/regenerate_clock_presets.py --update` copies `NAME.bin` into
   `assets/clock-presets`.
5. Add a `Preset` to `PRESETS` in `src/presets.rs` (`id` = `name`, `name` = `title`,
   `about` = `blurb`) and raise the array's length. `cargo test presets` checks every entry.
