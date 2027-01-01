pragma ComponentBehavior: Bound

import QtQuick
import Flow

// What the server has, as a plain list.
FocusScope {
    id: library

    signal chosen(url address, string id, string name, double startAt)

    property alias sending: catalogue.sending
    property var lines: []

    readonly property bool failed: catalogue.error !== ""
    // An address that is refused stays so until the application is started again.
    readonly property bool retriable: failed && String(catalogue.server) !== ""

    function reload() {
        catalogue.reload();
    }

    function seenFrom(id) {
        return catalogue.seenFrom(id);
    }

    function keep(id, position, duration) {
        catalogue.keep(id, position, duration);
    }

    function refresh() {
        catalogue.refresh();
    }

    function send() {
        catalogue.send();
    }

    function choose(index) {
        const video = catalogue.videos[index];
        const kept = video ? catalogue.progress[video.id] : undefined;
        if (video)
            library.chosen(catalogue.fileUrl(video.id), video.id, video.name, kept ? kept.position : 0);
        else if (library.retriable)
            catalogue.reload();
    }

    // A line the wheel has left behind is shown first: nothing plays that was not seen.
    function chooseCurrent() {
        const row = list.currentItem;
        if (row && (row.y + row.height <= list.contentY || row.y >= list.contentY + list.height))
            list.positionViewAtIndex(list.currentIndex, ListView.Contain);
        else
            library.choose(list.currentIndex);
    }

    Keys.onReturnPressed: library.chooseCurrent()
    Keys.onEnterPressed: library.chooseCurrent()

    Catalogue {
        id: catalogue
        onVideosChanged: {
            const was = list.currentIndex;
            const chosen = library.lines[was]?.id;
            // Array.from: under Qt 6.4, the list assigned as it is stays a view of the
            // catalogue's, and the line chosen would be read in the new one.
            library.lines = Array.from(catalogue.videos);
            // Now, so that the list moves its current line before it is set here, not after.
            list.forceLayout();
            const at = library.lines.findIndex(video => video.id === chosen);
            // Gone: the line at the same place, or the last one.
            list.currentIndex = at >= 0 ? at : Math.max(0, Math.min(was, list.count - 1));
            list.positionViewAtIndex(list.currentIndex, ListView.Contain);
        }
    }

    Rectangle {
        anchors.fill: parent
        color: "#0b1010"
    }

    Text {
        id: skipped
        textFormat: Text.PlainText
        anchors {
            top: parent.top
            left: parent.left
            right: parent.right
            margins: 56
        }
        elide: Text.ElideRight
        maximumLineCount: 1
        visible: catalogue.skipped.length > 0
        text: qsTr("Dossiers illisibles ou vides (%1) : ").arg(catalogue.skipped.length) + Array.from(catalogue.skipped).join(", ")
        color: "#95a3a1"
        font.pixelSize: 14
    }

    ListView {
        id: list
        objectName: "videos"
        anchors {
            top: parent.top
            bottom: parent.bottom
            left: parent.left
            right: parent.right
            leftMargin: 56
            rightMargin: 56
            topMargin: skipped.visible ? 80 + skipped.implicitHeight : 56
            bottomMargin: 56
        }
        focus: true
        clip: true
        // A copy, not bound: the line chosen is read in it before the list is replaced.
        model: library.lines
        delegate: Rectangle {
            id: row
            required property var modelData
            required property int index
            readonly property var kept: catalogue.progress[row.modelData.id]
            width: ListView.view.width
            height: 64
            color: ListView.isCurrentItem ? "#192121" : "transparent"
            Accessible.role: Accessible.ListItem
            Accessible.name: row.modelData.name
            Accessible.description: {
                if (!row.kept)
                    return "";
                const minutes = remaining.minutes;
                return (minutes === 1 ? qsTr("%1 minute restante") : qsTr("%1 minutes restantes")).arg(minutes);
            }
            Accessible.onPressAction: library.choose(row.index)

            Text {
                id: remaining
                textFormat: Text.PlainText
                anchors {
                    right: parent.right
                    rightMargin: 12
                    verticalCenter: parent.verticalCenter
                }
                readonly property int minutes: row.kept ? Math.ceil((row.kept.duration - row.kept.position) / 60) : 0
                text: row.kept ? qsTr("%1 min").arg(remaining.minutes) : ""
                color: "#95a3a1"
                font.pixelSize: 14
            }

            Column {
                anchors {
                    left: parent.left
                    right: remaining.left
                    margins: 12
                    verticalCenter: parent.verticalCenter
                }
                spacing: 4

                Text {
                    textFormat: Text.PlainText
                    width: parent.width
                    elide: Text.ElideRight
                    maximumLineCount: 1
                    text: row.modelData.name
                    color: row.ListView.isCurrentItem ? "#0cb5bc" : "#e5ebea"
                    font.pixelSize: 16
                }

                Text {
                    textFormat: Text.PlainText
                    width: parent.width
                    elide: Text.ElideMiddle
                    maximumLineCount: 1
                    visible: text !== ""
                    text: row.modelData.folder
                    color: "#95a3a1"
                    font.pixelSize: 14
                }
            }

            MouseArea {
                anchors.fill: parent
                onClicked: {
                    list.currentIndex = row.index;
                    library.choose(row.index);
                }
            }
        }
    }

    // Over the list, which would take the click.
    Column {
        anchors.centerIn: parent
        width: parent.width - 112
        spacing: 16

        Message {
            width: parent.width
            text: {
                // Not over a list that is only being read again.
                if (catalogue.loading && list.count === 0)
                    return qsTr("Chargement…");
                if (library.failed)
                    return catalogue.error;
                return list.count === 0 ? qsTr("Aucune vidéo dans la bibliothèque") : "";
            }
        }

        TextButton {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: library.retriable
            text: qsTr("Réessayer")
            onClicked: catalogue.reload()
        }
    }
}
