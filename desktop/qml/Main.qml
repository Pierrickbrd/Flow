import QtQuick
import QtQuick.Window
import Flow

Window {
    id: window

    title: "Flow"
    width: 1440
    height: 900
    visible: true
    color: "#0b1010"

    // What `flow-desktop <files or folders>` was given, set before the window is built. Without
    // any, the server's videos are listed.
    property var paths: []
    readonly property bool local: paths.length > 0
    // The video of the server that was chosen, and whether one is.
    property bool chosen: false
    property url address
    property string name
    // Whether mpv has somewhere to draw. It drops the picture of what is loaded before.
    property bool ready: false
    property bool blind: false

    function start() {
        if (player.files.length > 0)
            player.replay();
        else if (window.local)
            player.open(window.paths);
        else if (window.chosen)
            player.stream(window.address, window.name);
    }

    Component.onCompleted: {
        if (!window.local)
            library.reload();
    }

    Player {
        id: player
    }

    // Always there, under the list too: a video chosen has then nothing to wait for.
    VideoItem {
        objectName: "picture"
        anchors.fill: parent
        player: player
        // Said again if Qt has to rebuild the renderer.
        onReady: drawable => {
            window.ready = drawable;
            window.blind = !drawable;
            if (drawable)
                window.start();
        }
    }

    PlayerScreen {
        anchors.fill: parent
        visible: !library.visible
        focus: visible
        player: player
        window: window
        blind: window.blind
        canLeave: !window.local
        onClosed: {
            player.stop();
            window.chosen = false;
        }
    }

    LibraryScreen {
        id: library
        anchors.fill: parent
        visible: !window.local && !window.chosen
        focus: visible
        onChosen: (address, name) => {
            window.address = address;
            window.name = name;
            window.chosen = true;
            if (window.ready)
                window.start();
        }
    }
}
