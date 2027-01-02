import QtQuick
import Flow

// The magnifier, which stretches into a field in its place.
FocusScope {
    id: search

    // The magnifier was pressed.
    signal wanted()
    // Enter, in the field.
    signal entered()

    property bool open: false
    // How wide the field is.
    required property real room
    readonly property string text: field.text

    function enter() {
        (search.open ? field : magnifier).forceActiveFocus();
    }

    // Of a new search.
    function clear() {
        field.clear();
    }

    width: open ? room : Theme.buttonSize
    height: Theme.buttonSize

    Behavior on width {
        NumberAnimation {
            duration: 150
            easing.type: Easing.OutCubic
        }
    }

    IconButton {
        id: magnifier
        objectName: "search"
        visible: !search.open
        focus: true
        icon: "search"
        name: qsTr("Rechercher")
        onClicked: search.wanted()
    }

    SearchBox {
        id: field
        name: "field"
        anchors.fill: parent
        visible: search.open
        radius: height / 2
        label: qsTr("Rechercher un titre ou un fichier")
        hint: qsTr("Titre ou fichier")
        onEntered: search.entered()
    }
}
