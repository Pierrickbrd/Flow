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
    property string videoId
    property string name
    // Where the video chosen was left.
    property double startAt
    // Whether mpv has somewhere to draw. It drops the picture of what is loaded before.
    property bool ready: false
    property bool blind: false
    // The last position has left, or has had its time.
    property bool gone: false
    // How long a closing window gives the server, in milliseconds.
    property int lastWaitTime: 1000

    function start() {
        if (player.files.length > 0)
            player.replay();
        else if (window.local)
            player.open(window.paths);
        else if (window.chosen)
            player.stream(window.address, window.name, window.startAt, library.seenFrom(window.videoId));
    }

    function leave() {
        window.gone = true;
        window.close();
    }

    // Another window may have moved on since the list was read.
    onActiveChanged: {
        if (window.active && library.visible)
            library.refresh();
    }

    // The window stays until the server has the last position, a second at most.
    onClosing: close => {
        if (window.gone)
            return;
        playback.keep();
        // And what the server could not take before.
        library.send();
        if (library.sending) {
            close.accepted = false;
            lastWait.start();
        }
    }

    Timer {
        id: lastWait
        interval: window.lastWaitTime
        onTriggered: window.leave()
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
        id: playback
        objectName: "playback"
        anchors.fill: parent
        visible: !library.visible
        focus: visible
        player: player
        window: window
        blind: window.blind
        canLeave: !window.local
        onReached: (position, duration) => library.keep(window.videoId, position, duration)
        onClosed: {
            player.stop();
            window.chosen = false;
            library.refresh();
        }
    }

    LibraryScreen {
        id: library
        anchors.fill: parent
        visible: !window.local && !window.chosen
        focus: visible
        onSendingChanged: {
            if (!library.sending && lastWait.running)
                window.leave();
        }
        onChosen: (address, id, name, startAt) => {
            window.address = address;
            window.videoId = id;
            window.name = name;
            window.startAt = startAt;
            window.chosen = true;
            if (window.ready)
                window.start();
        }
    }
}
