pragma ComponentBehavior: Bound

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

    // What `flow-desktop <files or folders>` was given, set before the window is built.
    property var paths: []
    readonly property string name: player.files[player.current] ?? ""
    property bool showInfo: false
    property bool showList: false
    property bool drawable: true

    Player {
        id: player
    }

    function clock(seconds) {
        const whole = Math.max(0, Math.floor(seconds));
        const two = n => String(n).padStart(2, "0");
        return Math.floor(whole / 3600) + ":" + two(Math.floor(whole / 60) % 60) + ":" + two(whole % 60);
    }

    VideoItem {
        anchors.fill: parent
        player: player
        onReady: drawable => {
            window.drawable = drawable;
            // Said again if Qt has to rebuild the renderer: the list is opened once.
            if (!drawable || window.paths.length === 0)
                return;
            if (player.files.length === 0)
                player.open(window.paths);
            else
                player.play(player.current);
        }
    }

    Item {
        anchors.fill: parent
        focus: true
        Keys.onSpacePressed: player.togglePause()
        Keys.onLeftPressed: player.skip(-10)
        Keys.onRightPressed: player.skip(10)
        Keys.onEscapePressed: window.visibility = Window.Windowed
        Keys.onPressed: event => {
            if (event.key === Qt.Key_F)
                window.visibility = window.visibility === Window.FullScreen ? Window.Windowed : Window.FullScreen;
            else if (event.key === Qt.Key_N || event.key === Qt.Key_PageDown)
                player.step(1);
            else if (event.key === Qt.Key_P || event.key === Qt.Key_PageUp)
                player.step(-1);
            else if (event.key === Qt.Key_A)
                player.nextAudio();
            else if (event.key === Qt.Key_S)
                player.nextSubtitles();
            else if (event.key === Qt.Key_I)
                window.showInfo = !window.showInfo;
            else if (event.key === Qt.Key_L)
                window.showList = !window.showList;
        }
    }

    Text {
        textFormat: Text.PlainText
        anchors.centerIn: parent
        visible: text !== ""
        text: window.drawable ? player.error : qsTr("No picture: OpenGL is not available")
        color: "#e5ebea"
        font.pixelSize: 16
    }

    Timer {
        interval: 500
        running: window.showInfo
        repeat: true
        triggeredOnStart: true
        onTriggered: facts.text = window.name + "\n" + player.info()
    }

    Rectangle {
        visible: window.showInfo
        x: 24
        y: 24
        width: facts.implicitWidth + 24
        height: facts.implicitHeight + 24
        color: "#cc0b1010"

        Text {
            id: facts
            textFormat: Text.PlainText
            x: 12
            y: 12
            color: "#e5ebea"
            font.pixelSize: 14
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
        visible: window.showList

        ListView {
            anchors.fill: parent
            anchors.margins: 12
            clip: true
            model: player.files
            currentIndex: player.current
            delegate: Text {
                textFormat: Text.PlainText
                required property string modelData
                required property int index
                width: ListView.view.width
                padding: 6
                elide: Text.ElideMiddle
                text: modelData
                color: index === player.current ? "#0cb5bc" : "#e5ebea"
                font.pixelSize: 14

                MouseArea {
                    anchors.fill: parent
                    onClicked: player.play(parent.index)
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
        visible: window.paths.length > 0

        Text {
            id: times
            textFormat: Text.PlainText
            anchors {
                left: parent.left
                leftMargin: 24
                verticalCenter: parent.verticalCenter
            }
            text: (player.paused ? "❚❚  " : "▶  ") + window.clock(player.position) + " / " + window.clock(player.duration)
                + (window.name === "" ? "" : "   " + (player.current + 1) + "/" + player.files.length + "  " + window.name)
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
                width: player.duration > 0 ? parent.width * Math.min(1, player.position / player.duration) : 0
                height: parent.height
                color: "#0cb5bc"
            }

            MouseArea {
                anchors.fill: parent
                anchors.margins: -12
                onClicked: mouse => player.seek(player.duration * Math.max(0, Math.min(1, (mouse.x - 12) / track.width)))
            }
        }
    }
}
