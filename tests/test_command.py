import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class Command(unittest.TestCase):
    """The foredge command and its installer, with a stand-in for awww."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="foredge command ")
        self.addCleanup(temp.cleanup)
        self.home = Path(temp.name)
        self.bin = self.home / "bin"
        self.bin.mkdir()
        for tool in ("quickshell", "notify-send"):
            self.program(tool, "exit 0")
        self.program("awww", '[ "$1" != img ] || printf "%s\\n" "$@" >"$HOME/applied"')
        self.walls = self.home / "walls"
        self.walls.mkdir()
        self.env = {k: v for k, v in os.environ.items() if not k.startswith(("XDG_", "WALLPAPER_", "AWWW_", "FOREDGE_", "HYPRLAND_", "WAYLAND_"))}
        self.env.update(HOME=str(self.home), PATH=f"{self.bin}:{os.environ['PATH']}", WALLPAPER_DIR=str(self.walls),
                        CARGO_HOME=os.environ.get("CARGO_HOME", os.path.expanduser("~/.cargo")),
                        RUSTUP_HOME=os.environ.get("RUSTUP_HOME", os.path.expanduser("~/.rustup")))
        self.install()
        self.app = self.home / ".local/share/foredge"

    def program(self, name, body):
        path = self.bin / name
        path.write_text(f"#!/bin/sh\n{body}\n")
        path.chmod(0o755)

    def install(self, *args, code=0):
        run = subprocess.run([str(ROOT / "install.sh"), *args], env=self.env, capture_output=True, text=True, timeout=120)
        self.assertEqual(run.returncode, code, run.stderr)
        return run

    def foredge(self, *args, code=0, **extra):
        run = subprocess.run([str(self.home / ".local/bin/foredge"), *map(str, args)], env=dict(self.env, **extra),
                             capture_output=True, text=True, timeout=20)
        self.assertEqual(run.returncode, code, run.stderr)
        return run

    def applied(self):
        """The picture and the transition awww was last asked for."""
        path = self.home / "applied"
        args = path.read_bytes().split(b"\n") if path.exists() else None
        path.unlink(missing_ok=True)
        return args and [os.fsdecode(args[1]), args[args.index(b"--transition-type") + 1].decode()]

    def picture(self, name):
        path = self.walls / name
        subprocess.run([shutil.which("magick") or "convert", "-size", "16x10", "xc:#336699", f"png:{path}"], check=True)
        return path

    def test_set_uses_the_transition_from_the_settings_file(self):
        image = self.picture("--a b.png")
        self.foredge("set", image)
        self.assertEqual(self.applied(), [str(image), "fade"])
        settings = self.home / ".config/foredge/env"
        settings.parent.mkdir(parents=True)
        settings.write_text("WALLPAPER_TRANSITION=iris-close\n")
        self.foredge("set", image)
        self.assertEqual(self.applied(), [str(image), "outer"])
        self.foredge("set", self.walls / "none.png", code=66)
        self.foredge("set", code=2)
        self.assertIsNone(self.applied())

    def test_previous_and_random(self):
        self.foredge("previous", code=1)
        self.foredge("random", code=1)
        image, other = self.picture("a.png"), self.picture("b.png")
        state = self.home / ".local/state/foredge"
        state.mkdir(parents=True, exist_ok=True)
        (state / "previous").write_text(f"{image}\n")
        (state / "current").write_text(f"{image}\n")
        self.foredge("previous")
        self.assertEqual(self.applied()[0], str(image))
        self.foredge("random")
        self.assertEqual(self.applied()[0], str(other))
        other.unlink()
        image.unlink()
        self.foredge("previous", code=1)
        self.assertIsNone(self.applied())

    def test_state_of_the_older_name_is_used_until_there_is_new_state(self):
        old = self.home / ".local/state/wallpaper-picker"
        old.mkdir(parents=True)
        image = self.picture("a.png")
        (old / "current").write_text("/x.png\n")
        (old / "previous").write_text(f"{image}\n")
        self.foredge("previous")
        self.assertEqual(self.applied()[0], str(image))
        (self.home / ".local/state/foredge").mkdir()
        self.foredge("previous", code=1)

    def test_the_picker_gets_its_folders(self):
        self.program("quickshell", 'printf "%s\\n" "$FOREDGE_COMMAND" "$FOREDGE_STATE" "$FOREDGE_CACHE" "$WALLPAPER_DIR" "$@" >"$HOME/opened"')
        runtime = self.home / "run"
        runtime.mkdir()
        self.foredge(XDG_RUNTIME_DIR=str(runtime))
        self.assertEqual((self.home / "opened").read_text().splitlines(), [
            str(self.app / "foredge"), str(self.home / ".local/state/foredge"), str(self.home / ".cache/foredge"), str(self.walls),
            "-p", str(self.app / "ui"), "--no-color"])

    def test_install_again_and_uninstall(self):
        (self.app / "left over").touch()
        self.install()
        self.assertFalse((self.app / "left over").exists())
        self.assertEqual([p.name for p in self.app.parent.iterdir() if p.name.startswith(".foredge")], [])
        entry = self.home / ".local/share/applications/foredge.desktop"
        self.assertIn(f"Exec={self.home}/.local/bin/foredge random", entry.read_text())
        self.install("--uninstall")
        for path in (self.app, entry, self.home / ".local/bin/foredge"):
            self.assertFalse(os.path.lexists(path))

    def test_the_installer_leaves_a_stranger_alone(self):
        self.install("--uninstall")
        self.app.mkdir()
        (self.app / "novel.txt").write_text("mine")
        self.install(code=1)
        self.install("--uninstall", code=1)
        self.assertEqual((self.app / "novel.txt").read_text(), "mine")


    def test_random_survives_a_name_that_is_not_utf8(self):
        name = os.fsencode(self.walls) + b"/caf\xe9.png"
        os.rename(self.picture("x.png"), name)
        self.foredge("random")
        self.assertEqual(os.fsencode(self.applied()[0]), name)

    def test_a_picker_that_cannot_open_says_so(self):
        runtime = self.home / "run"
        runtime.mkdir()
        self.program("quickshell", "echo 'module not found'; exit 255")
        run = self.foredge(XDG_RUNTIME_DIR=str(runtime), code=255)
        self.assertIn(f"{runtime}/foredge.log", run.stderr)
        self.assertIn("module not found", (runtime / "foredge.log").read_text())

    def test_the_installer_names_a_command_that_works_and_an_old_quickshell(self):
        self.program("quickshell", "echo 'quickshell 0.2.1, revision abc'")
        run = self.install()
        self.assertIn("0.2.1 is too old", run.stderr)
        self.assertIn(f"Run {self.home}/.local/bin/foredge,", run.stdout)
        self.assertIn(str(self.walls), run.stdout)
        self.program("quickshell", "echo 'Quickshell 0.10.0 (revision , distributed by X)'")
        self.env["PATH"] = f"{self.home}/.local/bin:{self.env['PATH']}"
        run = self.install()
        self.assertEqual(run.stderr, "")
        self.assertIn("Run foredge,", run.stdout)


if __name__ == "__main__":
    unittest.main()
