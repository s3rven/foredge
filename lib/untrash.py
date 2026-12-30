#!/usr/bin/env python3
"""Put a file back from the trash: untrash.py PATH, the place it was thrown away from.

`gio trash --restore` needs a running gvfs; the trash itself is only two folders, `files` and
`info`, in the home data folder or at the top of another drive.
"""
import os
import shutil
import sys
from pathlib import Path
from urllib.parse import unquote


def trashes(path):
    data = os.environ.get("XDG_DATA_HOME") or os.path.expanduser("~/.local/share")
    yield Path(data, "Trash"), Path("/")
    for top in path.parents:
        yield top / f".Trash-{os.getuid()}", top
        yield top / ".Trash" / str(os.getuid()), top


def restore(path):
    found = []
    for trash, top in trashes(path):
        for info in (trash / "info").glob("*.trashinfo"):
            try:
                lines = info.read_text(errors="surrogateescape").splitlines()
            except OSError:
                continue
            was = next((line[5:] for line in lines if line.startswith("Path=")), "")
            kept = trash / "files" / info.name.removesuffix(".trashinfo")
            if was and top / unquote(was, errors="surrogateescape") == path and kept.exists():
                found.append((info.stat().st_mtime, info, kept))
    if not found or os.path.lexists(path):
        return False
    _, info, kept = max(found)
    path.parent.mkdir(parents=True, exist_ok=True)
    shutil.move(kept, path)
    info.unlink()
    return True


if __name__ == "__main__":
    sys.exit(0 if len(sys.argv) == 2 and restore(Path(os.path.abspath(sys.argv[1]))) else 1)
