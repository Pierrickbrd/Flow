pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Window
import Flow

// What is laid over the picture: where it stands, what went wrong, and the way out.
Item {
    id: screen

    signal closed()
    // Where the video stands, to be kept.
    signal reached(double position, double duration)

    required property Player player
    required property Window window
    // Nothing can be drawn on this machine.
    required property bool blind
    // Not when the application was started for its files: there is no list behind.
    required property bool canLeave

    readonly property string name: player.files[player.current] ?? ""
    // What the window was before full screen, and becomes again.
    property int unfilled: Window.Windowed
    property bool showInfo: false
    property bool showList: false

    function clock(seconds) {
        const whole = Math.max(0, Math.floor(seconds));
        const two = n => String(n).padStart(2, "0");
        return Math.floor(whole / 3600) + ":" + two(Math.floor(whole / 60) % 60) + ":" + two(whole % 60);
    }

    readonly property bool retriable: !blind && player.served && player.error !== ""

    // Every jump waits a moment: only a wait that lasts is said.
    readonly property bool stalled: player.settled && player.waiting
    property bool late: false

    onStalledChanged: late = false

    // Said only of what plays: a load and a failure have no position of their own, and until a
    // jump has arrived its target is only hoped for.
    function keep() {
        if (screen.player.settled && !screen.player.waiting && screen.player.error === ""
                && !screen.player.catchingUp())
            screen.reached(screen.player.position, screen.player.duration);
    }

    // The position before the last one: playing moves it by a frame, a jump by more.
    property double before: 0

    // Later: what mpv says with a pause or a jump may be that the connection was lost. A timer of
    // no time runs once all that mpv has to say at once has been read.
    Timer {
        id: later
        interval: 0
        onTriggered: screen.keep()
    }

    Connections {
        target: screen.player
        function onSettledChanged() {
            screen.before = screen.player.position;
        }
        function onPositionChanged() {
            if (Math.abs(screen.player.position - screen.before) > 2)
                later.restart();
            screen.before = screen.player.position;
        }
        function onWaitingChanged() {
            if (!screen.player.waiting)
                later.restart();
        }
        function onPausedChanged() {
            if (screen.player.paused)
                later.restart();
        }
    }

    Awake {
        objectName: "awake"
        on: screen.visible && screen.player.settled && !screen.player.paused
    }

    Timer {
        interval: 10000
        repeat: true
        running: screen.player.settled && !screen.player.paused
        onTriggered: screen.keep()
    }

    Timer {
        interval: 400
        running: screen.stalled
        onTriggered: screen.late = true
    }

    function toggleFullScreen() {
        if (screen.window.visibility === Window.FullScreen) {
            screen.window.visibility = screen.unfilled;
        } else {
            screen.unfilled = screen.window.visibility;
            screen.window.visibility = Window.FullScreen;
        }
    }

    function retry() {
        if (screen.retriable)
            screen.player.replay();
    }

    function close() {
        screen.keep();
        if (screen.window.visibility === Window.FullScreen)
            screen.toggleFullScreen();
        screen.closed();
    }

    Keys.onReturnPressed: screen.retry()
    Keys.onEnterPressed: screen.retry()
    Keys.onSpacePressed: screen.player.togglePause()
    Keys.onLeftPressed: screen.player.skip(-10)
    Keys.onRightPressed: screen.player.skip(10)
    Keys.onEscapePressed: event => {
        // Held a little long, the key that leaves full screen would leave the video too.
        if (event.isAutoRepeat)
            return;
        if (screen.window.visibility === Window.FullScreen)
            screen.toggleFullScreen();
        else if (screen.canLeave)
            screen.close();
    }
    Keys.onPressed: event => {
        if (event.key === Qt.Key_F)
            screen.toggleFullScreen();
        else if (event.key === Qt.Key_N || event.key === Qt.Key_PageDown)
            screen.player.step(1);
        else if (event.key === Qt.Key_P || event.key === Qt.Key_PageUp)
            screen.player.step(-1);
        else if (event.key === Qt.Key_A)
            screen.player.nextAudio();
        else if (event.key === Qt.Key_S)
            screen.player.nextSubtitles();
        else if (event.key === Qt.Key_I)
            screen.showInfo = !screen.showInfo;
        else if (event.key === Qt.Key_L)
            screen.showList = !screen.showList;
    }

    // mpv leaves the last picture of the video before.
    Rectangle {
        anchors.fill: parent
        color: "black"
        visible: !screen.player.settled
    }

    // Dark behind the words, as they stand over the picture too.
    Rectangle {
        anchors.centerIn: parent
        width: Math.max(message.contentWidth, again.visible ? again.width : 0) + 24
        height: words.height + 24
        visible: message.text !== ""
        color: "#cc0b1010"

        Column {
            id: words
            anchors.centerIn: parent
            width: screen.width - 48
            spacing: 16

            Message {
                id: message
                width: parent.width
                text: {
                    if (screen.blind)
                        return qsTr("Pas d’image : OpenGL n’est pas disponible");
                    if (screen.player.error !== "")
                        return screen.player.error;
                    return !screen.player.settled || screen.late ? qsTr("Chargement…") : "";
                }
            }

            TextButton {
                id: again
                anchors.horizontalCenter: parent.horizontalCenter
                visible: screen.retriable
                text: qsTr("Réessayer")
                onClicked: screen.retry()
            }
        }
    }

    Timer {
        interval: 500
        running: screen.visible && screen.showInfo
        repeat: true
        triggeredOnStart: true
        onTriggered: facts.text = screen.name + "\n" + screen.player.info()
    }

    Column {
        x: 24
        y: 24
        spacing: 16

        Rectangle {
            visible: screen.canLeave
            width: back.width + 24
            height: back.height + 24
            color: "#cc0b1010"

            TextButton {
                id: back
                anchors.centerIn: parent
                text: "← " + qsTr("Retour")
                onClicked: screen.close()
            }
        }

        Rectangle {
            visible: screen.showInfo
            width: facts.width + 24
            height: facts.height + 24
            color: "#cc0b1010"

            Text {
                id: facts
                textFormat: Text.PlainText
                x: 12
                y: 12
                width: Math.min(implicitWidth, screen.width - 72)
                wrapMode: Text.Wrap
                maximumLineCount: 20
                elide: Text.ElideRight
                color: "#e5ebea"
                font.pixelSize: 14
            }
        }
    }

    Rectangle {
        anchors {
            top: parent.top
            bottom: parent.bottom
            right: parent.right
        }
        width: 420
        color: "#e60b1010"
        visible: screen.showList

        ListView {
            anchors.fill: parent
            anchors.margins: 12
            clip: true
            model: screen.player.files
            currentIndex: screen.player.current
            delegate: Text {
                textFormat: Text.PlainText
                required property string modelData
                required property int index
                width: ListView.view.width
                padding: 6
                elide: Text.ElideMiddle
                maximumLineCount: 1
                text: modelData
                color: index === screen.player.current ? "#0cb5bc" : "#e5ebea"
                font.pixelSize: 14

                MouseArea {
                    anchors.fill: parent
                    onClicked: screen.player.play(parent.index)
                }
            }
        }
    }

    // A bench bar, not the player of the mock-up: it proves QML draws over the picture.
    Rectangle {
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
        }
        height: 56
        color: "#cc0b1010"

        Text {
            id: times
            textFormat: Text.PlainText
            anchors {
                left: parent.left
                leftMargin: 24
                verticalCenter: parent.verticalCenter
            }
            width: Math.min(implicitWidth, parent.width / 2)
            elide: Text.ElideRight
            maximumLineCount: 1
            text: (screen.player.paused ? "❚❚  " : "▶  ") + screen.clock(screen.player.position) + " / " + screen.clock(screen.player.duration)
                + (screen.name === "" ? "" : "   " + (screen.player.current + 1) + "/" + screen.player.files.length + "  " + screen.name)
            color: "#e5ebea"
            font.pixelSize: 14
        }

        Rectangle {
            id: track
            anchors {
                left: times.right
                right: parent.right
                leftMargin: 24
                rightMargin: 24
                verticalCenter: parent.verticalCenter
            }
            height: 4
            color: "#273231"

            Rectangle {
                width: screen.player.duration > 0 ? parent.width * Math.min(1, screen.player.position / screen.player.duration) : 0
                height: parent.height
                color: "#0cb5bc"
            }

            MouseArea {
                anchors.fill: parent
                anchors.margins: -12
                onClicked: mouse => screen.player.seek(screen.player.duration * Math.max(0, Math.min(1, (mouse.x - 12) / track.width)))
            }
        }
    }
}
