pragma ComponentBehavior: Bound

import QtQuick

// Over every page: the name, the four tabs, and the way back from a page opened over them.
FocusScope {
    id: header

    signal chosen(string category)
    signal back()
    signal everything()

    // That of the tab shown: films, series, animes, or none for the home page.
    property string category
    property bool canGoBack: false
    // Over a picture that has its own shade.
    property bool clear: false

    readonly property var names: [
        { category: "", name: qsTr("Accueil") },
        { category: "films", name: qsTr("Films") },
        { category: "series", name: qsTr("Séries") },
        { category: "animes", name: qsTr("Animés") }
    ]

    function enter() {
        tabs.itemAt(header.names.findIndex(tab => tab.category === header.category)).forceActiveFocus();
    }

    height: 80

    component Tab: Pressable {
        id: tab

        property bool current: false

        width: word.width
        height: Theme.buttonSize
        Accessible.role: Accessible.PageTab
        Accessible.selected: tab.current

        Text {
            id: word
            anchors.verticalCenter: parent.verticalCenter
            height: 20
            verticalAlignment: Text.AlignVCenter
            text: tab.label
            textFormat: Text.PlainText
            color: tab.current || tab.hovered ? Theme.ink : Theme.inkSoft
            font.family: Theme.textFont
            font.pixelSize: Theme.textSize
            font.weight: Font.DemiBold
        }

        Rectangle {
            y: 40
            width: parent.width
            height: 3
            radius: 1.5
            visible: tab.current
            color: Theme.accent
        }

        FocusRing {
            control: tab
            anchors.leftMargin: -10
            anchors.rightMargin: -10
        }
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.paper
        opacity: header.clear ? 0 : 0.94

        Behavior on opacity {
            NumberAnimation {
                duration: 150
            }
        }
    }

    IconButton {
        objectName: "back"
        x: 6
        y: 18
        visible: header.canGoBack
        icon: "arrow_back"
        name: qsTr("Retour")
        onClicked: header.back()
    }

    Image {
        x: Theme.margin
        y: 18
        width: 44
        height: 44
        source: "flow-mark.svg"
        sourceSize: Qt.size(88, 88)
    }

    Text {
        x: 108
        y: 24
        height: 32
        verticalAlignment: Text.AlignVCenter
        text: "Flow"
        textFormat: Text.PlainText
        color: Theme.ink
        font.family: Theme.titleFont
        font.pixelSize: Theme.brandSize
        font.weight: Font.Bold
    }

    Row {
        x: 216
        y: 18
        spacing: 32

        Repeater {
            id: tabs
            model: header.names
            delegate: Tab {
                required property var modelData
                required property int index

                label: modelData.name
                current: modelData.category === header.category
                onClicked: header.chosen(modelData.category)
                Keys.onLeftPressed: tabs.itemAt(index - 1)?.forceActiveFocus()
                Keys.onRightPressed: tabs.itemAt(index + 1)?.forceActiveFocus()
            }
        }
    }

    // Goes away with AllVideos.
    Tab {
        anchors.right: parent.right
        anchors.rightMargin: Theme.margin
        y: 18
        visible: !header.canGoBack
        label: qsTr("Toutes les vidéos")
        Accessible.role: Accessible.Button
        onClicked: header.everything()
    }
}
