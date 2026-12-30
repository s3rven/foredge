import QtQuick

// The bookmark: it hangs from the page that is on the desktop, and slips back into the book
// while that page is the one in front.
Item {
    id: ribbon

    required property Item book
    property int page: -1
    property color color: "white"

    readonly property real away: page - book.position
    readonly property real from: book.edge(away - 0.5)
    readonly property real to: book.edge(away + 0.5)
    readonly property real broad: Math.max(3, Math.min(26, (to - from) * 0.5))
    // Out once the page has left the front for good, so a single step does not flash it.
    readonly property real out: Math.max(0, Math.min(1, Math.abs(away) * 2.5 - 1.2)) * book.open * book.shown
    readonly property real drop: (64 + broad * 2) * out

    visible: page >= 0 && drop > 1
    x: Math.round(book.edgeAt((from + to) / 2, 0) - broad / 2)
    width: broad
    height: drop

    // Two slanted halves that start above the screen: their lower ends make the notch.
    component Half: Rectangle {
        property int side: 1
        x: side < 0 ? 0 : ribbon.broad / 2 - 0.5
        y: -ribbon.broad
        width: ribbon.broad / 2 + 0.5
        height: ribbon.drop + ribbon.broad / 2
        antialiasing: true
        transform: Matrix4x4 {
            matrix: Qt.matrix4x4(1, 0, 0, 0, side, 1, 0, side < 0 ? ribbon.broad / 2 : 0, 0, 0, 1, 0, 0, 0, 0, 1)
        }
    }
    component Cloth: Item {
        id: cloth
        property color dye
        Half { side: -1; color: cloth.dye }
        Half { side: 1; color: cloth.dye }
    }
    Cloth { x: 3; y: 2; dye: "black"; opacity: 0.4 }
    Cloth { dye: ribbon.color }
    // Darker where it comes out of the page.
    Rectangle {
        width: ribbon.broad
        height: Math.min(26, ribbon.drop * 0.5)
        gradient: Gradient {
            GradientStop { position: 0; color: Qt.rgba(0, 0, 0, 0.45) }
            GradientStop { position: 1; color: "transparent" }
        }
    }
}
