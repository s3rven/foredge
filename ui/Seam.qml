import QtQuick

// The front page's leading edge, in the colours the desktop could get. The long one is
// chosen. It is the edge itself, so it sweeps across the screen with the page.
Item {
    id: seam

    required property Item book
    property var palettes: []
    property int palette: 0
    property bool turning: false // swells while the colour is being chosen
    signal picked(int index)

    readonly property real at: book.edge(book.index - book.position - 0.5)
    readonly property real tilt: book.slant(at)
    readonly property real gap: 7
    readonly property real piece: 84
    width: 30
    height: book.height * Math.sqrt(1 + tilt * tilt) + 12
    x: book.edgeAt(at, book.height / 2)
    y: (book.height - height) / 2
    rotation: -Math.atan(tilt) * 180 / Math.PI
    transformOrigin: Item.Left
    property real known: palettes.length ? 1 : 0
    Behavior on known { NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }
    opacity: book.open * book.shown * known

    Column {
        Repeater {
            model: seam.palettes
            Item {
                id: part
                required property var modelData
                required property int index
                readonly property bool on: index === seam.palette
                width: seam.width
                height: on ? seam.height - (seam.palettes.length - 1) * (seam.piece + seam.gap) : seam.piece + seam.gap
                Behavior on height { NumberAnimation { duration: 340; easing.type: Easing.OutQuint } }
                Rectangle {
                    width: over.hovered ? 22 : seam.turning ? (part.on ? 22 : 9) : part.on ? 6 : 4
                    height: parent.height - seam.gap
                    color: part.modelData.primary
                    antialiasing: true
                    // Wide, it shows the rest of the theme too: second colour and background.
                    Row {
                        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
                        opacity: Math.max(0, Math.min(1, (parent.width - 9) / 8))
                        visible: opacity > 0
                        Rectangle { width: 5; height: parent.height; color: part.modelData.tertiary; antialiasing: true }
                        Rectangle { width: 5; height: parent.height; color: part.modelData.surface; antialiasing: true }
                    }
                    Behavior on width { NumberAnimation { duration: 260; easing.type: Easing.OutQuint } }
                }
                HoverHandler { id: over; cursorShape: Qt.PointingHandCursor }
                // Takes the press for itself: the picture below would set the wallpaper.
                TapHandler { gesturePolicy: TapHandler.WithinBounds; onTapped: seam.picked(part.index) }
            }
        }
    }
}
