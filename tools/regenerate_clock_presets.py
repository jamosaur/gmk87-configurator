"""Draws every generated clock preset again and compares each blob with the one the program
embeds (assets/clock-presets/ID.bin).

Usage: regenerate_clock_presets.py [--update] [OUT_DIR]

Each generator in GENERATORS runs in a process of its own, because the batches replace helpers
of clock_presets.py for themselves. Their blobs and pictures go to OUT_DIR/<generator>/ (a
temporary folder, removed afterwards, when no OUT_DIR is given). Prints every blob that differs
from, is missing from, or is extra in assets/clock-presets, and every one src/presets.rs does not
embed; exits with 1 if there is any. With --update the differing and missing blobs are copied
into assets/clock-presets instead."""
import filecmp
import os
import shutil
import subprocess
import sys
import tempfile

TOOLS = os.path.dirname(os.path.abspath(__file__))
CRATE = os.path.dirname(TOOLS)
ASSETS = os.path.join(CRATE, 'assets', 'clock-presets')
PRESETS_RS = os.path.join(CRATE, 'src', 'presets.rs')
# In the order of PRESETS in src/presets.rs, after the keyboard's own.
GENERATORS = [
    'clock_presets.py',
    'clock_faces/batch_a.py',
    'clock_faces/batch_b.py',
    'clock_faces/batch_c.py',
    'clock_faces/batch_d.py',
]
BLOB_SIZE = 0x40000


def main(argv):
    args = [a for a in argv[1:] if a != '--update']
    update = len(args) != len(argv) - 1
    if len(args) > 1 or any(a.startswith('-') for a in args):
        sys.exit(__doc__)
    out = args[0] if args else tempfile.mkdtemp(prefix='clock-presets-')
    try:
        return check(out, update)
    finally:
        if not args:
            shutil.rmtree(out)


def check(out, update):
    runs = []
    for script in GENERATORS:
        folder = os.path.join(out, os.path.splitext(os.path.basename(script))[0])
        os.makedirs(folder, exist_ok=True)
        for old in os.listdir(folder):
            if old.endswith('.bin'):
                os.remove(os.path.join(folder, old))
        cmd = [sys.executable, '-I', '-B', os.path.join(TOOLS, script), folder]
        runs.append((script, folder, subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)))

    with open(PRESETS_RS) as f:
        rust = f.read()
    made, problems, same = {}, [], 0
    for script, folder, run in runs:
        log = run.communicate()[0]
        if run.returncode != 0:
            problems.append('%s failed:\n%s' % (script, log))
            continue
        for name in sorted(n for n in os.listdir(folder) if n.endswith('.bin')):
            new, kept = os.path.join(folder, name), os.path.join(ASSETS, name)
            if name in made:
                problems.append('%s: drawn by both %s and %s' % (name, made[name], script))
                continue
            made[name] = script
            if os.path.getsize(new) != BLOB_SIZE:
                problems.append('%s: %d bytes from %s, not %d' % (name, os.path.getsize(new), script, BLOB_SIZE))
            elif not os.path.exists(kept) or not filecmp.cmp(new, kept, shallow=False):
                what = 'differs from' if os.path.exists(kept) else 'is missing from'
                if update:
                    shutil.copyfile(new, kept)
                    print('%s: copied to assets/clock-presets (%s)' % (name, script))
                else:
                    problems.append('%s: %s assets/clock-presets (%s)' % (name, what, script))
            else:
                same += 1
            if '"../assets/clock-presets/%s"' % name not in rust:
                problems.append('%s: not embedded by src/presets.rs' % name)
    if all(run.returncode == 0 for _, _, run in runs):
        for name in sorted(set(n for n in os.listdir(ASSETS) if n.endswith('.bin')) - set(made)):
            problems.append('%s: in assets/clock-presets, drawn by no generator' % name)

    print('%d generated, %d the same as in assets/clock-presets' % (len(made), same))
    for problem in problems:
        print(problem)
    return 1 if problems else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
