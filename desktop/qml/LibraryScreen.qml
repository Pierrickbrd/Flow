pragma ComponentBehavior: Bound

import QtQuick
import Flow

// What the server has, as a plain list.
FocusScope {
    id: library

    signal chosen(url address, string name)

    readonly property bool failed: catalogue.error !== ""
    // An address that is refused stays so until the application is started again.
    readonly property bool retriable: failed && String(catalogue.server) !== ""

    function reload() {
        catalogue.reload();
    }

    function choose(index) {
        const video = catalogue.videos[index];
        if (video)
            library.chosen(catalogue.fileUrl(video.id), video.name);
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
        text: qsTr("Dossiers illisibles (%1) : ").arg(catalogue.skipped.length) + Array.from(catalogue.skipped).join(", ")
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
        model: catalogue.videos
        delegate: Rectangle {
            id: row
            required property var modelData
            required property int index
            width: ListView.view.width
            height: 64
            color: ListView.isCurrentItem ? "#192121" : "transparent"
            Accessible.role: Accessible.ListItem
            Accessible.name: row.modelData.name
            Accessible.onPressAction: library.choose(row.index)

            Column {
                anchors {
                    left: parent.left
                    right: parent.right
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
                if (catalogue.loading)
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
