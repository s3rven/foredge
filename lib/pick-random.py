#!/usr/bin/env python3
"""Read the lines of scan-wallpapers.sh and print one other still at random.

A picture is drawn first and then one of its variants, so 36 recolours of one image do not
make it 36 times as likely. Clips stay a choice made by hand: a shuffle should not start a
video decoder on battery.
"""
import os
import random
import sys


def choose(lines, pick=random.choice):
    rows = [line.rstrip("\n").split("\t") for line in lines if line.count("\t") >= 5]
    by_stem = {os.path.splitext(row[0])[0]: row[0] for row in rows}

    def root(path):
        stem = os.path.splitext(path)[0]
        at = stem.find("-", stem.rfind("/") + 1)
        while at > 0:
            if stem[:at] in by_stem:
                return by_stem[stem[:at]]
            at = stem.find("-", at + 1)
        return path

    stacks = {}
    for path, _, _, current, _, folder, *_ in rows:
        archived = folder == "Archive" or folder.startswith("Archive/")
        if current != "1" and not archived and not path.lower().endswith((".mp4", ".webm", ".mkv")):
            stacks.setdefault(root(path), []).append(path)
    return pick(pick(list(stacks.values()))) if stacks else None


if __name__ == "__main__":
    chosen = choose(sys.stdin)
    if chosen is None:
        sys.exit(1)
    print(chosen)
