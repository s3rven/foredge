//@ pragma UseQApplication
//@ pragma ShellId foredge
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import "library.js" as Library

// Full-screen wallpaper picker. It runs only while it is open, and the desktop is not
// touched before Enter: browsing happens on this window, over everything.
ShellRoot {
    id: root

    // Set by the foredge command, which decides where everything lives.
    readonly property string backend: Quickshell.env("FOREDGE_LIB")
    readonly property string state: Quickshell.env("FOREDGE_STATE")
    readonly property string cache: Quickshell.env("FOREDGE_CACHE")
    readonly property string directory: Quickshell.env("WALLPAPER_DIR")

    property var library: []
    property var rows: [{ name: "All", items: [] }]
    property int row: 0
    property string query: ""
    property var items: []
    property int index: -1
    readonly property var item: items[index] || null

    property var palettes: []
    property int palette: 0
    property bool paletteTouched: false
    readonly property var colours: palettes[palette] || palettes[0] || null
    property color accent: colours ? colours.primary : theme.accent
    Behavior on accent { ColorAnimation { duration: 320; easing.type: Easing.OutCubic } }

    property var favourites: new Set()
    property bool leaving: false
    property bool typing: true // the pointer hides while the keyboard is in use
    property bool bare: false // the picture alone, no controls

    // The desktop's matugen colours, until the wallpaper in front brings its own.
    property var theme: ({ background: "#121318", surface: "#1f1f25", text: "#e3e1e9", subtext: "#c6c5d0", accent: "#c6c5d0", error: "#ffb4ab" })
    FileView {
        path: Quickshell.env("FOREDGE_THEME") || ""
        blockLoading: true
        onLoaded: try { root.theme = Object.assign({}, root.theme, JSON.parse(text())); } catch (e) { /* keep the fallback */ }
    }
    FileView { id: catalogueFile; path: root.directory + "/.wallpaper-library.json"; blockLoading: true; printErrors: false }
    FileView { id: historyFile; path: root.state + "/history"; blockLoading: true; printErrors: false }
    FileView { id: palettesFile; path: root.state + "/palettes"; blockLoading: true; printErrors: false }
    FileView { id: favouritesFile; path: root.state + "/favourites"; blockLoading: true; printErrors: false }
    FileView {
        id: currentFile
        path: root.state + "/current"
        blockLoading: true
        printErrors: false
        watchChanges: true
        onFileChanged: reload()
        onLoaded: if (root.leaving) root.landed(); else root.onDesktop = text().trim()
    }

    // The last scan opens the book at once; the new one replaces it if anything changed.
    readonly property string scanned: cache + "/library.tsv"
    FileView { id: lastScan; path: root.scanned; blockLoading: true; printErrors: false }
    Component.onCompleted: {
        const text = lastScan.text();
        // The current wallpaper has moved on since; the scan marks it in column four.
        if (text) load(Library.markCurrent(text, currentFile.text().trim()));
        else greeting = true;
    }
    Process {
        running: true
        command: ["bash", root.backend + "/scan-wallpapers.sh", root.directory]
        stdout: StdioCollector {
            onStreamFinished: {
                if (!text) { root.giveUp(); return; }
                if (text !== lastScan.text()) lastScan.setText(text);
                if (text !== root.loaded && !root.leaving && !root.query && root.row === 0) root.load(text);
                if (Library.unfinished(text)) filling.start();
            }
        }
    }

    // New pictures are filled in where they lie while the scan works on them; the book is put
    // in colour order once, at the end.
    Timer { id: filling; interval: 800; onTriggered: refill.running = true }
    Process {
        id: refill
        property int left: -1
        property int still: 0
        property string seen: ""
        command: ["bash", root.backend + "/scan-wallpapers.sh", root.directory]
        environment: ({ WALLPAPER_PICKER_CACHE_ONLY: "1" })
        stdout: StdioCollector {
            onStreamFinished: {
                if (!text || root.leaving) return;
                const now = Library.unfinished(text);
                refill.still = now === refill.left ? refill.still + 1 : 0;
                refill.left = now;
                // A damaged file never gets one; do not ask for it forever.
                if ((now === 0 || refill.still > 12) && !root.stacked && !root.pending) {
                    if (text !== root.loaded) root.relist(text, root.item ? root.item.path : "");
                    return;
                }
                if (text !== refill.seen) {
                    refill.seen = text;
                    root.library = Library.parse(text, catalogueFile.text(), root.directory);
                    root.items = Library.refreshed(root.items, root.library);
                    blades.items = root.items;
                }
                filling.start();
            }
        }
    }
    property string loaded: ""
    property bool greeting: false // never opened before: there is no toolbar, so name the keys once
    // An empty screen that holds the keyboard would look like a hang.
    function giveUp() {
        if (leaving) return;
        Quickshell.execDetached(["notify-send", "--app-name=Foredge", "No wallpapers found", directory]);
        close();
    }
    // The desktop's own wallpaper starts decoding right away. A video shows its still.
    Image {
        visible: false
        asynchronous: true
        autoTransform: true
        fillMode: Image.PreserveAspectCrop
        sourceSize: blades.pixels
        source: {
            const path = currentFile.text().trim();
            return blades.pixels.width > 0 ? blades.url(/\.(mp4|webm|mkv)$/i.test(path) ? root.state + "/current-image" : path) : "";
        }
        onStatusChanged: if (status === Image.Ready || status === Image.Error) blades.ready = true
    }

    function load(text) {
        const path = stage.opened && item ? item.path : currentFile.text().trim();
        loaded = text;
        if (!currentFile.text().trim()) blades.ready = true; // nothing was ever set: no picture to wait for
        library = Library.parse(text, catalogueFile.text(), directory);
        favourites = new Set(favouritesFile.text().split("\n").filter(Boolean));
        rows = Library.collections(library, favourites, historyFile.text(), Date.now());
        show(rows[0].items, path);
        stage.enter();
        if (greeting) say("keys");
        greeting = false;
    }

    // The same place in a library that lost or regained a file.
    function relist(text, path) {
        lastScan.setText(text);
        loaded = text;
        const name = rows[row].name;
        library = Library.parse(text, catalogueFile.text(), directory);
        rows = Library.collections(library, favourites, historyFile.text(), Date.now());
        row = Math.max(0, rows.findIndex(r => r.name === name));
        stacked = false;
        if (!library.length) { giveUp(); return; }
        if (!matches().length) forget();
        swap(matches(), path);
    }

    // A new set of pages fades in over a still of the old one. The still is taken by the next
    // frame, so the swap waits for it; anything that needs the pages before then calls settle().
    property var pending: null
    function swap(list, path) {
        pending = { list, path };
        still.opacity = 0.004;
        still.scheduleUpdate();
        tooLong.restart();
    }
    function settle() {
        if (!pending) return;
        const { list, path } = pending;
        pending = null;
        tooLong.stop();
        show(list, path);
        fading.restart();
    }
    Timer { id: tooLong; interval: 50; onTriggered: root.settle() }

    // Shows a set of pages, open at `path` when it is there.
    function show(list, path) {
        let at = list.findIndex(w => w.path === path);
        if (at < 0 && path) { // a variant: open at the page it is stacked under
            const kin = new Set(Library.stack(library, path).map(w => w.path));
            at = list.findIndex(w => kin.has(w.path));
        }
        at = list.length ? Math.max(0, at) : -1;
        // The same picture stays in front: so does the colour chosen for it.
        const kept = paletteTouched && item && at >= 0 && list[at].path === item.path;
        items = list;
        blades.items = list;
        blades.place(Math.max(0, at));
        index = at;
        if (!kept) dress();
        blades.resting = at;
        rest.restart(); // colours nobody has asked for yet are worked out here too
    }

    function go(to) {
        settle();
        if (saying === "trash" || saying === "about") saying = "";
        if (!items.length || leaving) return;
        to = Math.max(0, Math.min(items.length - 1, to));
        spelling = false;
        if (missed) { query = matched; missed = false; matches(); } // leafing drops the letters that found nothing
        if (to === index) return;
        index = to;
        blades.index = to;
        dress();
        // Full pictures only where the book stops: a held arrow would queue dozens of 4K decodes.
        rest.restart();
    }
    Timer {
        id: rest
        interval: 70
        onTriggered: {
            blades.resting = root.index;
            root.findPalettes();
        }
    }

    // --- palettes: read from the picker's cache at once, extracted when there is none ---
    FileView { id: schemes; blockLoading: true; printErrors: false }
    function dress() {
        paletteTouched = false;
        paletteScan.asked = paletteScan.running ? paletteScan.asked : "";
        if (!item) { palettes = []; return; }
        const cached = item.thumb.replace(/\.jpg$/, ".schemes-v1");
        schemes.path = cached !== item.thumb ? cached : "";
        palettes = schemes.path ? Library.palettes(schemes.text()) : [];
        choosePalette();
    }
    function choosePalette() {
        const wanted = Library.rememberedPalette(palettesFile.text(), item.path);
        palette = Math.max(0, palettes.findIndex(p => p.index === wanted));
    }
    function findPalettes() {
        // One at a time: the answer belongs to the picture it was started for.
        if (!item || palettes.length || paletteScan.running || item.path === paletteScan.asked) return;
        paletteScan.asked = item.path;
        paletteScan.running = true;
    }
    Process {
        id: paletteScan
        property string asked
        command: ["bash", root.backend + "/wallpaper-colours.sh", asked]
        stdout: StdioCollector { id: found }
        onExited: {
            if (root.item && root.item.path === asked && found.text) {
                root.palettes = Library.palettes(found.text);
                root.choosePalette();
            }
            root.findPalettes(); // the page has moved on since
        }
    }
    function turnPalette(by) {
        if (missed || !palettes.length) return;
        pickPalette((palette + by + palettes.length) % palettes.length);
    }
    function pickPalette(at) { palette = at; paletteTouched = true; swell.restart(); }
    Timer { id: swell; interval: 900 }

    // --- moving around ---
    function turnRow(by) {
        settle();
        forget();
        stacked = false;
        // Built again, as favourites may have changed since.
        const name = rows[row].name;
        rows = Library.collections(library, favourites, historyFile.text(), Date.now());
        row = (Math.max(0, rows.findIndex(r => r.name === name)) + by + rows.length) % rows.length;
        say("sets");
        swap(rows[row].items, item ? item.path : "");
    }
    // This folder first, then the whole library, archive included, then variants by their own name.
    property bool everywhere: false
    function matches() {
        const here = Library.search(rows[row].items, query);
        everywhere = false;
        if (!query || here.length) return here;
        const all = Library.search(Library.collapse(library), query);
        everywhere = all.length > 0;
        return everywhere ? all : Library.search(library, query);
    }
    function forget() { query = ""; matched = ""; spelling = false; missed = false; everywhere = false; }
    property bool spelling: false // the last thing done was typing, so Space belongs to the query
    property bool missed: false // the last letter matched nothing: the pages stay as they were
    property string matched: "" // the query those pages belong to
    function type(text) {
        query = text;
        spelling = text !== "";
        stacked = false;
        const found = matches();
        missed = query !== "" && !found.length;
        if (missed) return;
        matched = query;
        swap(found, query || !item ? "" : item.path);
    }
    property bool stacked: false // the pages are one picture's variants
    function openStack() {
        settle();
        if (!item) return;
        if (stacked) { stacked = false; saying = ""; swap(matches(), item.path); return; }
        const all = Library.stack(library, item.path);
        if (all.length < 2) { say("alone"); return; }
        stacked = true;
        say("stack");
        swap(all, item.path);
    }

    // --- the file itself ---
    // The first press asks, the second within its answer does it. The trash keeps the file.
    property var binned: []
    function bin() {
        settle();
        if (!item || leaving || trashing.running) return;
        if (item.path === currentFile.text().trim()) { say("in use"); return; }
        if (saying !== "trash") { say("trash"); return; }
        saying = "";
        trashing.item = item;
        trashing.command = ["gio", "trash", "--", item.path];
        trashing.running = true;
    }
    Process {
        id: trashing
        property var item
        onExited: code => {
            if (code !== 0) { root.say("failed"); return; }
            const lines = root.loaded.split("\n"), at = lines.findIndex(l => l.split("\t")[0] === item.path);
            const beside = root.items[root.index + 1] || root.items[root.index - 1];
            root.binned = root.binned.concat([{ path: item.path, line: lines[at], at }]);
            lines.splice(at, 1);
            root.relist(lines.join("\n"), beside ? beside.path : "");
            root.say("trashed");
        }
    }
    function unbin() {
        if (!binned.length || leaving || returning.running) return;
        returning.last = binned[binned.length - 1];
        returning.command = ["python3", backend + "/untrash.py", returning.last.path];
        returning.running = true;
    }
    Process {
        id: returning
        property var last
        onExited: code => {
            root.binned = root.binned.slice(0, -1);
            if (code !== 0) { root.say("failed"); return; }
            const lines = root.loaded.split("\n");
            lines.splice(last.at, 0, last.line);
            root.relist(lines.join("\n"), last.path);
            root.say("returned");
        }
    }

    property size extent: Qt.size(0, 0)
    function about() {
        settle();
        if (!item) return;
        extent = Qt.size(0, 0);
        measuring.command = item.live
            ? ["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0:s=x", item.path]
            : ["identify", "-ping", "-format", "%wx%h", item.path + "[0]"];
        measuring.running = true;
        say("about");
    }
    Process {
        id: measuring
        stdout: StdioCollector {
            onStreamFinished: { const m = /(\d+)x(\d+)/.exec(text); if (m) root.extent = Qt.size(Number(m[1]), Number(m[2])); }
        }
    }
    function reveal() {
        if (!item || leaving) return;
        const uri = "file://" + item.path.split("/").map(encodeURIComponent).join("/").replace(/'/g, "%27");
        Quickshell.execDetached(["gdbus", "call", "--session", "--dest", "org.freedesktop.FileManager1",
            "--object-path", "/org/freedesktop/FileManager1", "--method", "org.freedesktop.FileManager1.ShowItems", "['" + uri + "']", ""]);
        close();
    }

    // --- words: what is being typed, or a short answer to a key ---
    property string saying: ""
    function say(what) { saying = what; hush.restart(); }
    Timer { id: hush; interval: ({ keys: 12000, about: 5000, trash: 3500, trashed: 3500 })[root.saying] || 1500; onTriggered: root.saying = "" }
    readonly property var lines: {
        const line = (text, note, size, color) => ({ text, note, size, color });
        if (saying === "sets") return rows.map((r, i) => i === row ? line(r.name, r.items.length, 44, accent) : line(r.name, "", 24, theme.subtext));
        if (saying === "stack") return [line(items.length + " variants", "Ctrl+G goes back", 44)];
        if (saying === "alone") return [line("No variants", "", 44)];
        if (saying === "trash") return [line("Move to the trash?", "Delete again", 44, theme.error)];
        if (saying === "trashed") return [line("In the trash", "Ctrl Z brings it back", 44)];
        if (saying === "returned") return [line("Back again", "", 44)];
        if (saying === "in use") return [line("This one is on your desktop", "", 44)];
        if (saying === "failed") return [line("That did not work", "", 44, theme.error)];
        if (saying === "about" && item) {
            const small = extent.width && (extent.width < blades.pixels.width || extent.height < blades.pixels.height);
            return [line(item.title || item.name, "", 44, accent),
                line(item.folder, extent.width ? extent.width + " × " + extent.height + (small ? ", smaller than this screen" : "") : "", 24)];
        }
        if (saying === "keys") return [["← →", "turn the page"], ["Ctrl ← →", "next colour"], ["↑ ↓", "theme colour"], ["letters", "search"], ["Tab", "folders"],
            ["Space", "the picture alone"], ["Ctrl F", "favourite"], ["Ctrl G", "variants"], ["Ctrl R", "random"],
            ["Ctrl B", "back to the bookmark"], ["Ctrl I", "about it"], ["Ctrl O", "show the file"], ["Delete", "trash"], ["Enter", "set it"],
            ["Esc", "close, nothing changed"], ["F1", "these keys"]].map(([key, does]) => line(key, does, 24));
        if (!query) return [];
        const w = item;
        return missed || !w ? [line(query, "no match", 64, theme.error)]
            : [line(query, (index + 1) + " of " + items.length + (everywhere ? row ? " in all folders" : " in the archive" : ""), 64, accent), line(w.title || w.folder, "", 24)];
    }

    function jumpFamily(by) {
        settle();
        if (!item) return;
        let to = index;
        while (items[to + by] && items[to + by].group === item.group) to += by;
        if (items[to + by]) go(to + by);
        else go(to);
    }
    // Back to the page with the ribbon: the one on the desktop.
    readonly property int marked: { const path = onDesktop; return items.findIndex(w => w.path === path); }
    property string onDesktop: ""
    function goBack() {
        settle();
        if (marked < 0 && !leaving) { // not among these pages: all of them, then
            forget(); stacked = false; row = 0;
            swap(rows[0].items, onDesktop);
        } else go(marked);
    }
    function shuffle() {
        settle();
        if (items.length < 2) return;
        let to = index;
        while (to === index) to = Math.floor(Math.random() * items.length);
        go(to);
    }
    function star() {
        settle();
        if (!item) return;
        const next = new Set(favourites);
        if (!next.delete(item.path)) next.add(item.path);
        favourites = next;
        favouritesFile.setText([...next].join("\n") + (next.size ? "\n" : ""));
    }

    // --- leaving ---
    // One step back; from the first page of all, out.
    function back() { stacked ? openStack() : query ? type("") : close(); }
    function set() {
        settle();
        if (!item || leaving) return;
        blades.resting = index;
        const same = item.path === currentFile.text().trim();
        leaving = true;
        look.restart(); // the front opens to the whole screen
        if (same && !paletteTouched) {
            // Already the one, unless the desktop lost it: a daemon that died, a clip that stopped.
            detach([backend + "/restore-wallpaper.sh", "if-lost"], {});
            stage.leave();
            return;
        }
        const env = paletteTouched ? { WALLPAPER_PICKER_LOG: "1", WALLPAPER_PICKER_PALETTE: String(palettes[palette].index) } : { WALLPAPER_PICKER_LOG: "1" };
        detach([backend + "/apply-wallpaper.sh", item.path, "none"], env);
        late.start();
    }
    Process { id: applying }
    // Its own session, so it outlives this window; the launcher's lock must not go with it.
    function detach(script, env) {
        applying.environment = env;
        applying.command = ["setsid", "-f", "bash", "-c", "exec 9>&- >/dev/null 2>&1; exec bash \"$@\"", "foredge", ...script];
        applying.running = true;
    }
    // The script writes `current` once the wallpaper is up. This window shows the same picture,
    // so nothing is seen to change until it dissolves and the windows are back.
    function landed() { if (item && currentFile.text().trim() === item.path) stage.leave(); }
    Timer { id: late; interval: 2500; onTriggered: stage.leave() }
    function close() { if (!leaving) { leaving = true; stage.leave(); } }

    IpcHandler {
        target: "picker"
        function close(): string { const was = root.leaving; root.close(); return was ? "leaving" : "closing"; }
    }

    PanelWindow {
        id: stage

        property bool opened: false
        property real presence: 0

        function enter() {
            if (opened) return;
            opened = true;
            arrive.start();
        }
        anchors { top: true; bottom: true; left: true; right: true }
        color: "transparent"
        exclusionMode: ExclusionMode.Ignore
        WlrLayershell.namespace: "foredge"
        WlrLayershell.layer: WlrLayer.Overlay
        WlrLayershell.keyboardFocus: root.leaving ? WlrKeyboardFocus.None : WlrKeyboardFocus.Exclusive

        // The book opens over the windows: pages come in from both sides while the desktop
        // dissolves into its own wallpaper. Leaving runs it backwards.
        ParallelAnimation {
            id: arrive
            NumberAnimation { target: stage; property: "presence"; to: 1; duration: 200; easing.type: Easing.OutCubic }
            NumberAnimation { target: blades; property: "open"; from: 0; to: 1; duration: blades.calm ? 0 : 680; easing.type: Easing.BezierSpline; easing.bezierCurve: [0.25, 0.6, 0.1, 1, 1, 1] }
        }
        NumberAnimation { id: look; target: blades; property: "open"; to: root.bare || root.leaving ? 0 : 1; duration: blades.calm ? 0 : 420; easing.type: Easing.BezierSpline; easing.bezierCurve: [0.3, 0.5, 0.1, 1, 1, 1] }
        function leave() { late.stop(); arrive.stop(); depart.start(); gone.start(); }
        // Animations wait for frames, and a locked or sleeping screen asks for none.
        Timer { id: gone; interval: 1200; onTriggered: Qt.quit() }
        SequentialAnimation {
            id: depart
            NumberAnimation { target: stage; property: "presence"; to: 0; duration: 280; easing.type: Easing.InOutQuad }
            ScriptAction { script: Qt.quit() }
        }
        Connections {
            target: root
            function onBareChanged() { arrive.stop(); look.restart(); }
        }

        Item {
            id: face
            anchors.fill: parent
            opacity: stage.presence
            layer.enabled: stage.presence < 1
            focus: true

            Keys.onPressed: event => {
                event.accepted = true;
                if ([Qt.Key_Control, Qt.Key_Shift, Qt.Key_Alt, Qt.Key_AltGr, Qt.Key_Meta].includes(event.key)) return;
                root.typing = true;
                if (root.saying === "keys" || root.saying === "about" || (root.saying === "trash" && event.key !== Qt.Key_Delete)) root.saying = "";
                blades.hovered = -1;
                blades.cornered = false;
                const ctrl = event.modifiers & Qt.ControlModifier;
                if (root.leaving) return;
                switch (event.key) {
                case Qt.Key_Left: ctrl ? root.jumpFamily(-1) : root.go(root.index - 1); break;
                case Qt.Key_Right: ctrl ? root.jumpFamily(1) : root.go(root.index + 1); break;
                case Qt.Key_PageUp: root.jumpFamily(-1); break;
                case Qt.Key_PageDown: root.jumpFamily(1); break;
                case Qt.Key_Home: root.go(0); break;
                case Qt.Key_End: root.go(root.items.length - 1); break;
                case Qt.Key_Up: root.turnPalette(-1); break;
                case Qt.Key_Down: root.turnPalette(1); break;
                case Qt.Key_F1: root.say("keys"); break;
                case Qt.Key_Tab: root.turnRow(1); break;
                case Qt.Key_Backtab: root.turnRow(-1); break;
                case Qt.Key_Delete: if (!event.isAutoRepeat) root.bin(); break;
                case Qt.Key_Return: case Qt.Key_Enter: if (!root.missed) root.set(); break;
                case Qt.Key_Escape: root.back(); break;
                case Qt.Key_Backspace: if (root.query) root.type(ctrl ? "" : root.query.slice(0, -1)); break;
                case Qt.Key_Space: root.spelling ? root.type(root.query + " ") : root.bare = !root.bare; break;
                default:
                    if (ctrl && event.key === Qt.Key_R) root.shuffle();
                    else if (ctrl && event.key === Qt.Key_F) root.star();
                    else if (ctrl && event.key === Qt.Key_G) root.openStack();
                    else if (ctrl && event.key === Qt.Key_B) root.goBack();
                    else if (ctrl && event.key === Qt.Key_I) root.about();
                    else if (ctrl && event.key === Qt.Key_O) root.reveal();
                    else if (ctrl && event.key === Qt.Key_Z) root.unbin();
                    else if (!ctrl && event.text && event.text > " ") root.type(root.query + event.text);
                    else event.accepted = false;
                }
            }

            Blades {
                id: blades
                anchors.fill: parent
                pixels: Qt.size(Math.round(width * stage.devicePixelRatio), Math.round(height * stage.devicePixelRatio))
                accent: root.accent
                calm: Quickshell.env("FOREDGE_STILL") === "1"
                favourites: root.favourites
                ink: words.opacity
                reach: words.reach
                onTurned: at => root.go(at)
            }
            // The old pages while a new set comes in.
            ShaderEffectSource {
                id: still
                anchors.fill: parent
                sourceItem: blades
                live: false
                opacity: 0
                visible: opacity > 0
                onScheduledUpdateCompleted: root.settle()
                NumberAnimation { id: fading; target: still; property: "opacity"; from: 1; to: 0; duration: 260; easing.type: Easing.OutCubic }
            }

            MouseArea {
                anchors.fill: parent
                hoverEnabled: true
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                cursorShape: root.typing ? Qt.BlankCursor : Qt.PointingHandCursor
                property real turned: 0
                property bool dragged: false
                onPressed: dragged = false
                onPositionChanged: mouse => {
                    root.typing = false;
                    const at = blades.itemAt(mouse.x, mouse.y);
                    if (pressedButtons & Qt.LeftButton && at !== root.index) { dragged = true; root.go(at); }
                    blades.hovered = at === root.index ? -1 : at;
                    blades.cornered = blades.inCorner(mouse.x, mouse.y);
                }
                onExited: { blades.hovered = -1; blades.cornered = false; }
                onClicked: mouse => {
                    if (root.leaving) return;
                    if (mouse.button === Qt.RightButton) { root.bare ? root.bare = false : root.back(); return; }
                    if (dragged) return; // letting go of the pages is not a choice
                    if (blades.inCorner(mouse.x, mouse.y)) { root.star(); return; }
                    const at = blades.itemAt(mouse.x, mouse.y);
                    if (root.bare) root.bare = false;
                    else if (at === root.index) root.set();
                    else root.go(at);
                }
                onWheel: wheel => {
                    // On a touchpad the page follows the fingers; a wheel turns one per notch. Both
                    // report pixels, but only fingers have a beginning and an end.
                    const px = Math.abs(wheel.pixelDelta.x) > Math.abs(wheel.pixelDelta.y) ? wheel.pixelDelta.x : wheel.pixelDelta.y;
                    if (wheel.phase !== Qt.NoScrollPhase) { root.settle(); if (px && !root.leaving) blades.push(-px / 190); return; }
                    turned += wheel.angleDelta.y + wheel.angleDelta.x;
                    const steps = Math.trunc(turned / 120);
                    if (steps) { turned -= steps * 120; root.go(root.index - steps); }
                }
            }

            Seam {
                book: blades
                palettes: root.palettes
                palette: root.palette
                visible: !root.missed && root.palettes.length > 0
                turning: swell.running
                onPicked: at => root.pickPalette(at)
            }
            Ribbon { book: blades; page: root.marked; color: root.theme.accent }
            Words {
                id: words
                book: blades
                lines: root.lines.length ? root.lines : lines // the last words stay while they fade
                shown: root.lines.length > 0 && (!root.bare || root.saying !== "") && !root.leaving
                ink: root.theme.text
                faint: root.theme.subtext
            }
        }
    }
}
