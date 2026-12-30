import QtQuick
import QtMultimedia

// A live wallpaper playing in the front page, silent. Loaded by name, so the picker works
// without Qt Multimedia: those pages then show their still.
Item {
    id: clip
    property alias source: player.source
    readonly property bool ready: player.playbackState === MediaPlayer.PlayingState && player.position > 0
    readonly property Item picture: frame

    MediaPlayer {
        id: player
        videoOutput: output
        loops: MediaPlayer.Infinite
        onSourceChanged: play()
    }
    VideoOutput { id: output; anchors.fill: parent; fillMode: VideoOutput.PreserveAspectCrop }
    ShaderEffectSource { id: frame; visible: false; sourceItem: output; hideSource: true }
}
