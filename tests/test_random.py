import importlib.util
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("pick_random", ROOT / "lib/pick-random.py")
pick_random = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pick_random)


def line(path, current=0):
    folder, name = path.rsplit("/", 1)
    return f"/w/{path}\t{name}\t/t.jpg\t{current}\t#112233\t{folder}\t1\t2\n"


class RandomWallpaper(unittest.TestCase):
    def test_a_stack_counts_once_and_clips_archive_and_current_never(self):
        offered = []

        def pick(values):
            offered.append(values)
            return values[0]
        lines = [line("Sea/a.png"), line("Sea/a-red.png"), line("Sea/a-red-v2.png"), line("Sea/b.png"),
                 line("Sea/now.png", 1), line("Live/rain.MP4"), line("Archive/x.png"), line("Archive/dark/y.png")]
        self.assertEqual(pick_random.choose(lines, pick), "/w/Sea/a.png")
        self.assertEqual(offered[0], [["/w/Sea/a.png", "/w/Sea/a-red.png", "/w/Sea/a-red-v2.png"], ["/w/Sea/b.png"]])

    def test_nothing_else_to_show(self):
        self.assertIsNone(pick_random.choose([line("Sea/now.png", 1), "broken line\n"]))


if __name__ == "__main__":
    unittest.main()
