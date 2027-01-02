pragma ComponentBehavior: Bound

import QtQuick
import Flow

// Over every page: the name, the four tabs, the search, what Flow is made with, and the way back
// from a page opened over them.
FocusScope {
    id: header

    signal chosen(string category)
    signal back()
    // A search is wanted.
    signal searched()
    // What Flow is made with.
    signal about()
    // Enter, in the field of the search.
    signal entered()

    // That of the tab shown: films, series, animes, or none for the home page.
    property string category
    property bool canGoBack: false
    // The page shown is that of the search: its words are written here.
    property bool searching: false
    readonly property string text: search.text
    // The keyboard is where they are written.
    readonly property bool writing: searching && search.activeFocus
    // Over a picture that has its own shade.
    property bool clear: false

    readonly property var names: [
        { category: "", name: qsTr("Accueil") },
        { category: "films", name: qsTr("Films") },
        { category: "series", name: qsTr("Séries") },
        { category: "animes", name: qsTr("Animés") }
    ]

    // For a new search.
    function erase() {
        search.clear();
    }

    function enter() {
        if (header.searching)
            search.enter();
        else
            tabs.itemAt(header.names.findIndex(tab => tab.category === header.category)).forceActiveFocus();
    }

    height: 80

    component Name: Tab {
        height: Theme.buttonSize
        lineAt: 40
        font.family: Theme.textFont
        font.pixelSize: Theme.textSize
        font.weight: Font.DemiBold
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
        id: names
        x: 216
        y: 18
        spacing: 32

        Repeater {
            id: tabs
            model: header.names
            delegate: Name {
                required property var modelData
                required property int index

                label: modelData.name
                current: !header.searching && modelData.category === header.category
                onClicked: header.chosen(modelData.category)
                Keys.onLeftPressed: tabs.itemAt(index - 1)?.forceActiveFocus()
                Keys.onRightPressed: {
                    if (index + 1 < tabs.count)
                        tabs.itemAt(index + 1).forceActiveFocus();
                    else
                        search.enter();
                }
            }
        }
    }

    SearchField {
        id: search
        anchors.right: parent.right
        anchors.rightMargin: Theme.margin + (explain.visible ? explain.width + 12 : 0)
        y: 18
        open: header.searching
        // Beside the tabs, however narrow the window.
        room: Math.min(400, header.width - Theme.margin - names.x - names.width - Theme.gutter)
        onWanted: header.searched()
        onEntered: header.entered()
        Keys.onLeftPressed: tabs.itemAt(tabs.count - 1).forceActiveFocus()
        Keys.onRightPressed: {
            if (explain.visible)
                explain.forceActiveFocus();
        }
    }

    // shortcut: on its own in the header until there are settings, where it goes.
    IconButton {
        id: explain
        objectName: "about"
        anchors.right: parent.right
        anchors.rightMargin: Theme.margin
        y: 18
        visible: !header.searching
        icon: "info_outline"
        name: qsTr("À propos")
        onClicked: header.about()
        Keys.onLeftPressed: search.enter()
    }
}
