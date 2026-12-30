import QtQuick

// The library as a book lying open: the wallpaper in front at its real size and place, the
// rest fanned out to both sides, thinner and thinner until they are only page edges.
// All of it follows one number, `position`; a key press just sends that number somewhere.
Item {
    id: blades

    property var items: []
    property int index: 0
    property real position: 0
    property real velocity: 0
    property real open: 0      // 0 the front fills the screen, 1 the book is open
    property int resting: -1   // the item worth decoding in full, with its neighbours
    property bool ready: false // the front is sharp enough to cover the desktop
    property real shown: ready ? 1 : 0
    Behavior on shown { NumberAnimation { duration: 300; easing.type: Easing.InOutQuad } }
    property int hovered: -1
    property bool cornered: false // the pointer is on the corner that folds
    property bool calm: false     // no big movement: pages change at once
    property size pixels
    property real ink: 0
    property vector2d reach: Qt.vector2d(1, 1)
    property var favourites: new Set()
    property color accent: "white"

    readonly property real lean: 0.23
    readonly property real spread: 2.2      // how fast pages get thinner
    readonly property real sides: width * 0.22
    readonly property int near: 13          // pages per side that show their picture
    readonly property real half: width / 2
    readonly property int count: items.length
    // A side with nothing left gives its room to the front.
    readonly property real leftEdge: -half + sides * open * room(position)
    readonly property real rightEdge: half - sides * open * room(count - 1 - position)

    // The desktop's tile spring is 0.36 s; the whole screen moves here, so a little longer.
    readonly property real pace: 2 * Math.PI / 0.46

    function room(n) { return n > 0 ? n / (n + 0.35) : 0; }

    // Straight x of the edge `u` items from the front. shaders/pages.frag holds the inverse.
    function edge(u) {
        if (Math.abs(u) < 0.5) return leftEdge + (rightEdge - leftEdge) * (0.5 + 0.5 * Math.sin(Math.PI * u));
        const beyond = u > 0 ? count - 1 - position : position, t = Math.abs(u) - 0.5;
        const inner = u > 0 ? rightEdge : -leftEdge;
        if (beyond <= 0) return Math.sign(u) * half;
        const at = inner + (half - inner) * Math.min(1, t / (t + spread) * (beyond + spread) / beyond);
        return u > 0 ? at : -at;
    }

    // Where the edge with straight x crosses a height of the screen.
    function slant(x) { return lean * (1 - Math.abs(x) / half); }
    function edgeAt(x, py) { return half + x + slant(x) * (py - height / 2); }

    // The item under a point of the screen.
    function itemAt(px, py) {
        const shift = lean * (py - height / 2), flat = px - half - shift;
        const x = flat > 0 ? flat / (1 - shift / half) : flat / (1 + shift / half);
        if (x >= leftEdge && x <= rightEdge) return index;
        const way = x > rightEdge ? 1 : -1, inner = way > 0 ? rightEdge : -leftEdge;
        const beyond = way > 0 ? count - 1 - position : position;
        const r = Math.min(0.9999, (way * x - inner) / Math.max(0.001, half - inner)) * beyond / (beyond + spread);
        return Math.max(0, Math.min(count - 1, Math.round(position + way * (spread * r / (1 - r) + 0.5))));
    }

    // The front page's top right corner, where a click folds it.
    function inCorner(px, py) {
        return open === 1 && count > 0 && py < 90 && itemAt(px, py) === index && px > edgeAt(edge(index - position + 0.5), py) - 90;
    }

    onIndexChanged: {
        if (calm && !held) { position = index; velocity = 0; return; }
        // A long way becomes a short riffle; the pages between would only flicker past.
        const far = index - position;
        if (Math.abs(far) > 9) position = index - Math.sign(far) * 9;
        ticker.running = !held;
    }

    // Fingers on the touchpad hold the page itself; letting go hands their speed to the spring.
    property bool held: false
    property real pushedAt: 0
    signal turned(int index)
    function push(by) {
        const now = Date.now(), dt = Math.max(4, Math.min(60, now - pushedAt)) / 1000;
        if (!held) velocity = 0;
        held = true;
        pushedAt = now;
        ticker.running = false;
        const to = Math.max(-0.3, Math.min(count - 0.7, position + by));
        velocity += ((to - position) / dt - velocity) * 0.35;
        position = to;
        turned(Math.max(0, Math.min(count - 1, Math.round(position))));
        letGo.restart();
    }
    Timer {
        id: letGo
        interval: 60
        onTriggered: {
            blades.held = false;
            const thrown = Math.max(-3, Math.min(3, blades.velocity * 0.1));
            blades.turned(Math.max(0, Math.min(blades.count - 1, Math.round(blades.position + thrown))));
            ticker.running = true;
        }
    }
    function place(at) { held = false; letGo.stop(); index = at; position = at; velocity = 0; ticker.running = false; }

    FrameAnimation {
        id: ticker
        running: false
        onTriggered: {
            const dt = Math.min(frameTime, 0.04), away = blades.position - blades.index;
            const push = (blades.velocity + blades.pace * away) * dt, fade = Math.exp(-blades.pace * dt);
            blades.position = blades.index + (away + push) * fade;
            blades.velocity = (blades.velocity - blades.pace * push) * fade;
            if (Math.abs(blades.position - blades.index) < 0.0003 && Math.abs(blades.velocity) < 0.003) {
                blades.position = blades.index; blades.velocity = 0; running = false;
            }
        }
    }

    function url(path) { return path ? "file://" + encodeURI(path).replace(/#/g, "%23").replace(/\?/g, "%3F") : ""; }

    // The colours as a picture one pixel high. A plain-text PPM needs no file and no canvas.
    Image {
        id: colours
        visible: false
        smooth: true
        mipmap: true
        retainWhileLoading: true
        source: {
            if (!blades.count) return "";
            const px = blades.items.map(w => {
                const c = w.color || "#3a3a40";
                return [1, 3, 5].map(at => parseInt(c.slice(at, at + 2), 16)).join(" ");
            });
            const text = "P3\n" + px.length + " 1\n255\n" + px.join("\n") + "\n";
            return "data:image/x-portable-pixmap;base64," + Qt.btoa(text.split("").map(c => c.charCodeAt(0)));
        }
    }
    // It loads in line behind the thumbnails. Until then the pages are plain, not holes.
    Rectangle { id: blank; visible: false; width: 1; height: 1; color: "#26262b"; layer.enabled: true }
    ShaderEffect {
        anchors.fill: parent
        z: -blades.near * 2 // under every blade
        visible: blades.count > 0 && blades.open > 0
        property var colours: colours.implicitWidth > 0 ? colours : blank
        property real lean: blades.lean
        property vector2d screen: Qt.vector2d(width, height)
        property real leftEdge: blades.leftEdge
        property real rightEdge: blades.rightEdge
        property real spread: blades.spread
        property real position: blades.position
        property real count: blades.count
        fragmentShader: "shaders/pages.frag.qsb"
    }

    Repeater {
        model: blades.near * 2 + 1

        Item {
            id: blade
            required property int index
            // Slot k always holds an item congruent to k, so a page keeps its picture while it is in sight.
            readonly property int at: {
                const slots = blades.near * 2 + 1, first = Math.round(blades.position) - blades.near;
                return first + ((index - first) % slots + slots) % slots;
            }
            readonly property var item: at >= 0 && at < blades.count ? blades.items[at] : null
            readonly property real away: at - blades.position
            readonly property real front: { const t = Math.max(0, 1 - Math.abs(away)); return t * t * (3 - 2 * t); }
            readonly property real from: blades.edge(away - 0.5)
            readonly property real to: blades.edge(away + 0.5)
            function reach(x) { return Math.abs(blades.lean * (1 - Math.abs(x) / blades.half)) * blades.height / 2 + 2; }

            visible: item !== null && to - from > 0.3
            z: front - Math.abs(away)
            x: blades.half + from - reach(from)
            width: blades.half + to + reach(to) - x
            height: blades.height

            Image {
                id: lowImage
                visible: false
                asynchronous: true
                // Without a thumbnail yet: the picture itself, but never at its full size.
                readonly property bool raw: blade.item !== null && blade.item.thumb === blade.item.path
                autoTransform: true
                fillMode: Image.PreserveAspectCrop
                sourceSize: raw ? Qt.size(800, 500) : Qt.size(0, 0)
                source: blade.item && !(raw && blade.item.live) ? blades.url(blade.item.thumb) : ""
            }
            Image {
                id: highImage
                visible: false
                asynchronous: true
                autoTransform: true
                fillMode: Image.PreserveAspectCrop
                sourceSize: blades.pixels
                // A clip has a full-size still next to its thumbnail.
                source: blade.item && blades.resting >= 0 && Math.abs(blade.at - blades.resting) <= 1
                    ? blades.url(blade.item.live ? lowImage.raw ? "" : blade.item.thumb.replace("/thumbs/", "/live/").replace(/\.jpg$/, ".png") : blade.item.path) : ""
            }
            Loader {
                id: clip
                width: blades.width
                height: blades.height
                readonly property string wanted: blade.item && blade.item.live && blade.at === blades.resting && blades.ready ? blade.item.path : ""
                onWantedChanged: wanted ? setSource("Clip.qml", { source: blades.url(wanted) }) : source = ""
            }
            ShaderEffect {
                anchors.fill: parent
                readonly property bool hasLow: lowImage.status === Image.Ready
                readonly property bool hasHigh: highImage.status === Image.Ready
                visible: hasLow || hasHigh
                // At the first open the desktop stays until its own wallpaper is sharp here.
                opacity: blade.at === blades.index ? blades.shown : 1
                property var low: hasLow ? lowImage : highImage
                readonly property bool playing: clip.item !== null && clip.item.ready
                property var high: playing ? clip.item.picture : hasHigh ? highImage : lowImage
                property real lowAspect: low.implicitWidth / Math.max(1, low.implicitHeight)
                property real highAspect: playing ? blades.width / blades.height : high.implicitWidth / Math.max(1, high.implicitHeight)
                property real focus_: hasHigh || playing ? 1 : 0
                Behavior on focus_ { enabled: blades.ready; NumberAnimation { duration: 280; easing.type: Easing.OutCubic } }
                // The pages beside the front are decoded too; further out they go soft.
                property real sharp: focus_ * Math.max(0, Math.min(1, 2 - Math.abs(blade.away)))
                property real lean: blades.lean
                property vector2d screen: Qt.vector2d(blades.width, blades.height)
                property vector4d box: Qt.vector4d(blade.x, 0, blade.width, blade.height)
                property real from: blade.from
                property real to: blade.to
                property real centre: (blade.from + blade.to) / 2 * (1 - blade.front)
                property real zoom: 1 + 0.07 * (1 - blade.front)
                property real front: blade.front
                property real side: blade.away < 0 ? -1 : 1
                property real light: blade.at === blades.hovered ? 1 : 0.86
                Behavior on light { NumberAnimation { duration: 140 } }
                property real ink: blades.ink
                property vector2d reach: blades.reach
                readonly property bool starred: blade.item !== null && blades.favourites.has(blade.item.path)
                readonly property bool lifted: blades.cornered && blade.at === blades.index
                property real folded: starred ? lifted ? 0.8 : 1 : lifted ? 0.4 : 0
                Behavior on folded { enabled: blades.shown === 1; NumberAnimation { duration: 260; easing.type: Easing.OutQuint } }
                property real ear: 74 * folded * blade.front * blades.open
                property color paper: blades.accent
                property color rim: Qt.alpha(blades.accent, 0.5 * blades.open)
                fragmentShader: "shaders/blade.frag.qsb"
            }
        }
    }
}
