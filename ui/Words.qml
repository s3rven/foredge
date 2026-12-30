import QtQuick

// Text is a guest here: it comes when there is something to say, set along the lean of the
// page, and leaves. `lines` are { text, note, size, color }, the last one lowest.
Item {
    id: words

    required property Item book
    property var lines: []
    property bool shown: false
    property color ink: "white"
    property color faint: "grey"
    readonly property real at: book.edge(book.index - book.position - 0.5)
    readonly property vector2d reach: Qt.vector2d(wide, tall)
    property real wide: (column.width + 100) / 0.6
    property real tall: (column.height + 54) / 0.6
    Behavior on wide { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }
    Behavior on tall { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }
    anchors.fill: parent
    opacity: shown ? 1 : 0
    visible: opacity > 0
    Behavior on opacity { NumberAnimation { duration: words.shown ? 160 : 320; easing.type: Easing.OutCubic } }

    Column {
        id: column
        y: parent.height - height - 54
        Repeater {
            model: words.lines
            Item {
                id: row
                required property var modelData
                readonly property real size: modelData.size || 22
                width: line.width
                height: size * 1.36
                Row {
                    id: line
                    // Each line starts where the page's edge is at its own height.
                    x: words.book.edgeAt(words.at, column.y + row.y + row.height / 2) + 46
                    spacing: row.size * 0.5
                    Text {
                        id: main
                        text: row.modelData.text
                        color: row.modelData.color || words.ink
                        font { pixelSize: row.size; weight: row.size > 30 ? Font.Bold : Font.Medium; letterSpacing: row.size > 30 ? -row.size * 0.02 : 0 }
                    }
                    Text {
                        anchors.baseline: main.baseline
                        text: row.modelData.note || ""
                        color: words.faint
                        font.pixelSize: Math.max(17, row.size * 0.42)
                    }
                }
            }
        }
    }
}
