.pragma library
// The library as the picker needs it: the lines of scan-wallpapers.sh in colour order, with
// stacks of variants, readable names, collections and search. Tested by tests/test_library.mjs.

const FAMILIES = ["red", "orange", "yellow", "green", "teal", "blue", "purple", "pink", "neutral"];
const BANDS = [
    ["orange", 15, 45], ["yellow", 45, 70], ["green", 70, 160], ["teal", 160, 200],
    ["blue", 200, 250], ["purple", 250, 292], ["pink", 292, 345],
];

function familyOf(hex) {
    if (!/^#[0-9a-f]{6}$/i.test(hex)) return "neutral";
    const [r, g, b] = [1, 3, 5].map(at => parseInt(hex.slice(at, at + 2), 16) / 255);
    const max = Math.max(r, g, b), chroma = max - Math.min(r, g, b);
    if (chroma < 0.05 || max === 0 || chroma / max < 0.25) return "neutral";
    let hue = (max === r ? ((g - b) / chroma) % 6 : max === g ? (b - r) / chroma + 2 : (r - g) / chroma + 4) * 60;
    if (hue < 0) hue += 360;
    const band = BANDS.find(([, from, to]) => hue >= from && hue < to);
    return band ? band[0] : "red";
}

// Words a title keeps small, unless it starts with one.
const SMALL = new Set("a an and as at by for from in into of on or over the to under with".split(" "));

function readableName(name) {
    const base = name.replace(/\.(jpe?g|png|webp|gif|avif|jxl|mp4|webm|mkv)$/i, "").replace(/[-_]?[0-9a-f]{16,}$/i, "");
    if (/^wallhaven-[a-z0-9]{6}$/i.test(base)) return "";
    if (/^(ChatGPT Image|Screenshot)\b/i.test(base)) return "";
    if (/^(IMG|DSC|PXL|wp)[\s_-]?\d/i.test(base)) return "";
    if (/^[a-z0-9]+$/i.test(base.replace(/_p\d+$/, "")) && /\d/.test(base)) return "";
    if (base.replace(/[^a-z]/gi, "").length < 3) return "";
    return base.replace(/[-_]+/g, " ").trim().split(/\s+/)
        .map((word, i) => i > 0 && SMALL.has(word) ? word : word[0].toUpperCase() + word.slice(1)).join(" ");
}

// Lower case and without accents, so "meza" finds "Meža".
function plain(text) { return text.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase(); }

function parse(rows, catalogue, directory) {
    let known = {};
    try {
        const parsed = JSON.parse(catalogue);
        if (parsed.version === 1 && parsed.wallpapers) known = parsed.wallpapers;
    } catch (e) { /* the catalogue is optional */ }
    const out = [];
    for (const row of rows.split("\n")) {
        const f = row.split("\t");
        if (f.length < 2 || !f[0]) continue;
        const details = known[f[0].startsWith(directory + "/") ? f[0].slice(directory.length + 1) : f[0]] || {};
        const color = /^#[0-9a-f]{6}/i.test(f[4] || "") ? f[4].slice(0, 7).toLowerCase() : "";
        const title = (typeof details.title === "string" && details.title.trim()) || readableName(f[1]);
        const tags = Array.isArray(details.tags) ? details.tags.filter(t => typeof t === "string") : [];
        const folder = f[5] || "Root", live = /\.(mp4|webm|mkv)$/i.test(f[0]);
        out.push({
            path: f[0], name: f[1], thumb: f[2] || f[0], current: f[3] === "1", color, folder, live,
            mtime: parseInt(f[6], 10) || 0, group: familyOf(color),
            brightness: /^\d{1,3}$/.test((f[7] || "").trim()) ? Number(f[7]) : -1,
            title, resolution: typeof details.resolution === "string" ? details.resolution : "",
            words: plain([f[1], title, folder, familyOf(color), live ? "live video" : "", ...tags].join(" ")),
        });
    }
    return out.sort((a, b) => FAMILIES.indexOf(a.group) - FAMILIES.indexOf(b.group)
        || b.brightness - a.brightness || a.name.localeCompare(b.name));
}

// Pictures that are new here have no thumbnail or colour yet; a scan makes those in the
// background and lists the picture itself until they are there.
function unfinished(rows) {
    return rows.split("\n").filter(row => { const f = row.split("\t"); return f[0] && (f[2] === f[0] || !f[4]); }).length;
}

// The same pages in the same order, with what a later scan has found out about them.
function refreshed(items, later) {
    const known = new Map(later.map(w => [w.path, w]));
    return items.map(w => {
        const now = known.get(w.path);
        return now && (now.thumb !== w.thumb || now.color !== w.color) ? now : w;
    });
}

// A remembered scan with today's current wallpaper marked in it.
function markCurrent(rows, path) {
    return rows.split("\n").map(row => {
        const f = row.split("\t");
        if (f.length > 3) f[3] = f[0] === path ? "1" : "0";
        return f.join("\t");
    }).join("\n");
}

// "<stem>-<anything>" beside "<stem>" is a variant of it. One card per stack: the
// variant on the desktop, else the original, else the first.
function rootsOf(items) {
    const byStem = new Map(items.map(w => [w.path.replace(/\.[^./]+$/, ""), w.path]));
    return items.map(w => {
        const stem = w.path.replace(/\.[^./]+$/, "");
        for (let i = stem.indexOf("-", stem.lastIndexOf("/") + 1); i > 0; i = stem.indexOf("-", i + 1)) {
            const root = byStem.get(stem.slice(0, i));
            if (root) return root;
        }
        return w.path;
    });
}

function collapse(items) {
    const kept = new Map(), roots = rootsOf(items);
    const rank = (w, root) => w.current ? 0 : w.path === root ? 1 : 2;
    items.forEach((w, i) => {
        const k = kept.get(roots[i]);
        if (!k || rank(w, roots[i]) < rank(k, roots[i])) kept.set(roots[i], w);
    });
    return items.filter((w, i) => kept.get(roots[i]) === w);
}

// Every variant in the stack of the picture at `path`, the original first.
function stack(items, path) {
    const at = items.findIndex(w => w.path === path);
    if (at < 0) return [];
    const roots = rootsOf(items), root = roots[at];
    return items.filter((w, i) => roots[i] === root).sort((a, b) => (b.path === root) - (a.path === root) || a.name.localeCompare(b.name));
}

const archived = w => /^(archive|old)(\/|$)/i.test(w.folder);

// apply-wallpaper.sh appends "TIME<TAB>PATH". Newest first; one replaced within 15 s was only tried.
function recent(history, limit) {
    const rows = history.split("\n").filter(l => l.includes("\t")).map(l => {
        const tab = l.indexOf("\t");
        // Qt's Date.parse wants +02:00, the log has +0200.
        return { at: Date.parse(l.slice(0, tab).replace(/([+-]\d\d)(\d\d)$/, "$1:$2")), path: l.slice(tab + 1) };
    });
    const paths = new Set();
    let next = NaN;
    for (let i = rows.length - 1; i >= 0 && paths.size < limit; i--) {
        const tried = next - rows[i].at >= 0 && next - rows[i].at < 15000;
        next = rows[i].at;
        if (!tried) paths.add(rows[i].path);
    }
    return [...paths];
}

// The rows Tab walks through. Empty ones are left out.
function collections(items, favourites, history, now) {
    const active = items.filter(w => !archived(w) || w.current);
    const used = new Set(history.split("\n").map(l => l.slice(l.indexOf("\t") + 1)));
    const byPath = new Map(items.map(w => [w.path, w]));
    const fresh = active.filter(w => !w.current && !used.has(w.path) && Math.abs(now - w.mtime * 1000) < 86400000);
    const out = [
        { name: "All", items: collapse(active) },
        { name: "New", items: fresh.sort((a, b) => b.mtime - a.mtime) },
        { name: "Favourites", items: items.filter(w => favourites.has(w.path)) },
        { name: "Recent", items: recent(history, 60).map(p => byPath.get(p)).filter(Boolean) },
    ];
    const folders = [...new Set(items.map(w => w.folder))].filter(f => f !== "Current" && f !== "Root");
    folders.sort((a, b) => archived({ folder: a }) - archived({ folder: b }) || a.localeCompare(b));
    for (const folder of folders) out.push({ name: folder, items: collapse(items.filter(w => w.folder === folder)) });
    return out.filter((c, i) => i === 0 || c.items.length > 0);
}

// Every word must be found; words that start with a term come first.
function search(items, query) {
    const terms = plain(query).split(/\s+/).filter(Boolean);
    if (!terms.length) return items;
    const starts = w => terms.every(t => (" " + w.words).search(new RegExp("[\\s_-]" + t.replace(/[^a-z0-9]/g, "\\$&"))) >= 0);
    const found = items.filter(w => terms.every(t => w.words.includes(t)));
    const first = found.filter(starts);
    return first.concat(found.filter(w => !first.includes(w)));
}

function palettes(text) {
    return text.split("\n").map(l => l.trim().split(" ")).filter(p => p.length === 4 && /^[0-3]$/.test(p[0]))
        .map(p => ({ index: Number(p[0]), primary: p[1].slice(0, 7), tertiary: p[2].slice(0, 7), surface: p[3].slice(0, 7) }));
}

function rememberedPalette(text, path) {
    const row = text.split("\n").find(l => /^[0-3]\t/.test(l) && l.slice(2) === path);
    return row ? Number(row[0]) : 0;
}
