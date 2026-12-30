import os
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class Untrash(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="foredge trash ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.file = self.root / "walls/50% blå #1.png"
        self.file.parent.mkdir()
        self.env = dict(os.environ, XDG_DATA_HOME=str(self.root / "data"))

    def throw(self, text, trash=None, path=None, name="a.png", age=0):
        from urllib.parse import quote
        trash = trash or self.root / "data/Trash"
        for part in ("files", "info"):
            (trash / part).mkdir(parents=True, exist_ok=True)
        (trash / "files" / name).write_text(text)
        info = trash / "info" / f"{name}.trashinfo"
        info.write_text(f"[Trash Info]\nPath={quote(str(path or self.file))}\nDeletionDate=2026-12-30T12:00:00\n")
        os.utime(info, (1000 - age, 1000 - age))

    def restore(self):
        return subprocess.run([str(ROOT / "foredge"), "untrash", str(self.file)], env=self.env, stderr=subprocess.DEVNULL, timeout=10).returncode

    def test_the_newest_one_comes_back_with_its_name(self):
        self.throw("old", name="a.png", age=50)
        self.throw("new", name="a.2.png")
        self.throw("other", name="b.png", path=self.root / "walls/other.png")
        self.assertEqual(self.restore(), 0)
        self.assertEqual(self.file.read_text(), "new")
        self.assertEqual(sorted(p.name for p in (self.root / "data/Trash/info").iterdir()), ["a.png.trashinfo", "b.png.trashinfo"])

    def test_a_file_in_the_way_is_never_replaced(self):
        self.throw("old")
        self.file.write_text("mine")
        self.assertEqual(self.restore(), 1)
        self.assertEqual(self.file.read_text(), "mine")

    def test_the_trash_of_another_drive(self):
        self.throw("far", trash=self.root / f".Trash-{os.getuid()}", path=self.file.relative_to(self.root))
        self.assertEqual(self.restore(), 0)
        self.assertEqual(self.file.read_text(), "far")

    def test_nothing_to_bring_back(self):
        self.assertEqual(self.restore(), 1)


if __name__ == "__main__":
    unittest.main()
