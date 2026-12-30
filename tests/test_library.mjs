import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const ui = vm.createContext({});
vm.runInContext(readFileSync(join(here, "../ui/library.js"), "utf8").replace(/^\.pragma library$/m, ""), ui);
const plain = (value) => JSON.parse(JSON.stringify(value));

const dir = "/w";
const rows = [
  ["Sea/night-snow.png", "#102040", 12], ["Sea/night-snow-red.png", "#802020", 30], ["Sea/night-snow-red-v2.png", "#902020", 31],
  ["Sea/wallhaven-abc123.jpg", "#3366aa", 40], ["Cars/fyfx4t95fn9h1.jpg", "#808080", 50], ["Cars/red_road.jpg", "#cc4422", 44],
  ["Archive/old-tree.jpg", "#338844", 35], ["Live/rain.mp4", "#223344", 20], ["Sea/no-colour.png", "", ""],
  ["Sea/lavender.png", "#c1c1ff", 80], ["Sea/dim.png", "#0a0a12", 4], ["Sea/teal b.png", "#22aa99", 60],
].map(([path, color, brightness], i) => ({ path: `${dir}/${path}`, name: path.split("/")[1], folder: path.split("/")[0], color, brightness, mtime: 1000 + i }));
const line = (w, current) => [w.path, w.name, `/t/${w.name}.jpg`, w.path === current ? 1 : 0, w.color.toUpperCase(), w.folder, w.mtime, w.brightness].join("\t");
const current = rows[2].path;
const catalogue = JSON.stringify({ version: 1, wallpapers: { "Sea/wallhaven-abc123.jpg": { title: "Harbour", tags: ["rain", "boats"], resolution: "3840x2160" } } });
const items = ui.parse(rows.map((w) => line(w, current)).join("\n") + "\n", catalogue, dir);
const names = (list) => plain(list.map((w) => w.name));
const at = (name) => items.find((w) => w.name === name);

assert.deepEqual(plain(items.map((w) => [w.name, w.group, w.title])), [
  ["red_road.jpg", "red", "Red Road"],
  ["night-snow-red-v2.png", "red", "Night Snow Red V2"],
  ["night-snow-red.png", "red", "Night Snow Red"],
  ["old-tree.jpg", "green", "Old Tree"],
  ["teal b.png", "teal", "Teal B"],
  ["wallhaven-abc123.jpg", "blue", "Harbour"],
  ["rain.mp4", "blue", "Rain"],
  ["night-snow.png", "blue", "Night Snow"],
  ["lavender.png", "neutral", "Lavender"],
  ["fyfx4t95fn9h1.jpg", "neutral", ""],
  ["dim.png", "neutral", "Dim"],
  ["no-colour.png", "neutral", "No Colour"],
], "colour order, families and readable names");
assert.equal(at("wallhaven-abc123.jpg").resolution, "3840x2160");
const titled = (name) => plain(ui.parse(`/w/${name}\t${name}\t/t/x.jpg\t0\t#102040\tSea\t1\t12\n`, "", dir))[0].title;
assert.equal(titled("wheat-field-with-cypresses.jpg"), "Wheat Field with Cypresses");
assert.equal(titled("the_road-to__nowhere.png"), "The Road to Nowhere", "a small word is large at the start");
assert.equal(titled("-late-night.png"), "Late Night");
assert.deepEqual(plain(items.filter((w) => w.live).map((w) => w.name)), ["rain.mp4"]);

assert.deepEqual(names(ui.collapse(items)), ["red_road.jpg", "night-snow-red-v2.png", "old-tree.jpg", "teal b.png", "wallhaven-abc123.jpg", "rain.mp4", "lavender.png", "fyfx4t95fn9h1.jpg", "dim.png", "no-colour.png"], "a stack shows the variant on the desktop");
assert.deepEqual(names(ui.stack(items, at("night-snow-red-v2.png").path)),
  ["night-snow.png", "night-snow-red-v2.png", "night-snow-red.png"], "a stack opens with the original first");
assert.equal(ui.stack(items, at("lavender.png").path).length, 1);
assert.deepEqual(plain(ui.stack(items, "/w/gone.png")), [], "a picture that left the library has no stack");
const reread = ui.parse(rows.map((w) => line(w, current)).join("\n") + "\n", catalogue, dir);
assert.equal(ui.stack(reread, at("night-snow.png").path).length, 3, "found by path, not by object: a rescan makes new ones");

// Tried for under 15 s is not used; the log writes +0200, which Qt cannot read.
const time = (s) => `2026-12-01T10:00:${String(s).padStart(2, "0")}+0200`;
const history = [[time(0), rows[0]], [time(5), rows[3]], [time(40), rows[4]], [time(59), rows[0]]].map(([t, w]) => `${t}\t${w.path}`).join("\n") + "\n";
assert.deepEqual(plain(ui.recent(history, 60)), ["/w/Sea/night-snow.png", "/w/Cars/fyfx4t95fn9h1.jpg", "/w/Sea/wallhaven-abc123.jpg"]);

const sets = ui.collections(items, new Set([rows[5].path]), history, 1000 * 1000);
assert.deepEqual(plain(sets.map((s) => s.name)), ["All", "New", "Favourites", "Recent", "Cars", "Live", "Sea", "Archive"]);
assert.ok(!names(sets[0].items).includes("old-tree.jpg"));
assert.ok(!names(sets[1].items).includes("night-snow.png"), "a used file is not new");
assert.deepEqual(plain(ui.collections([], new Set(), "", 0)), [{ name: "All", items: [] }]);

assert.deepEqual(names(ui.search(items, "rain boats")), ["wallhaven-abc123.jpg"]);
assert.equal(ui.search(items, "rain").length, 2);
assert.equal(ui.search(items, "a.*(").length, 0);
assert.equal(ui.search(items, "").length, items.length);
const forest = ui.parse("/w/Meža ceļš.jpg\tMeža ceļš.jpg\t/t/a.jpg\t0\t#112233\tRoot\t1\t9", "", dir);
assert.equal(ui.search(forest, "meza CELS").length, 1);
assert.equal(ui.search(forest, "meža").length, 1);

// A picture still without a thumbnail or colour keeps its page while both arrive.
const early = "/w/b.png\tb.png\t/w/b.png\t0\t\tRoot\t1\t\n/w/a.png\ta.png\t/t/a.jpg\t0\t#cc2200\tRoot\t1\t40\n";
const later = early.replace("\t/w/b.png\t0\t\tRoot\t1\t", "\t/t/b.jpg\t0\t#cc2200\tRoot\t1\t90");
assert.equal(ui.unfinished(early), 1);
assert.equal(ui.unfinished(later), 0);
const before = ui.parse(early, "", dir), after = ui.refreshed(before, ui.parse(later, "", dir));
assert.deepEqual(names(after), names(before));
assert.equal(after.find((w) => w.name === "b.png").thumb, "/t/b.jpg");
assert.equal(after.find((w) => w.name === "a.png"), before.find((w) => w.name === "a.png"));

assert.deepEqual(plain(ui.palettes("0 #AABBCC #112233 #000000\n4 #111111 #222222 #333333\njunk\n2 #ddeeffAA #445566 #000000\n")),
  [{ index: 0, primary: "#AABBCC", tertiary: "#112233", surface: "#000000" }, { index: 2, primary: "#ddeeff", tertiary: "#445566", surface: "#000000" }]);
assert.equal(ui.rememberedPalette("2\t/a b.png\n1\t/c.png\n", "/a b.png"), 2);
assert.equal(ui.rememberedPalette("2\t/a b.png\n", "/a"), 0);

const moved = ui.parse(ui.markCurrent(rows.map((w) => line(w, current)).join("\n"), rows[0].path), "", dir);
assert.deepEqual(names(moved.filter((w) => w.current)), ["night-snow.png"]);
console.log("library tests passed");
