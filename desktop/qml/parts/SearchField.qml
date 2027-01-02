import QtQuick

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

    Rectangle {
        anchors.fill: parent
        visible: search.open
        radius: height / 2
        color: Theme.surface
        border.color: Theme.accent
        border.width: field.activeFocus ? 2 : 0

        Icon {
            x: 14
            anchors.verticalCenter: parent.verticalCenter
            name: "search"
            color: field.activeFocus ? Theme.ink : Theme.inkSoft
        }

        TextInput {
            id: field
            objectName: "field"
            x: 48
            width: parent.width - x - erase.width
            height: parent.height
            verticalAlignment: TextInput.AlignVCenter
            clip: true
            // As many as the server takes.
            maximumLength: 200
            activeFocusOnTab: true
            selectByMouse: true
            color: Theme.ink
            selectionColor: Theme.accent
            selectedTextColor: Theme.inkOnAccent
            font.family: Theme.textFont
            font.pixelSize: Theme.textSize
            Accessible.role: Accessible.EditableText
            Accessible.name: qsTr("Rechercher un titre ou un fichier")
            onAccepted: search.entered()
        }

        Text {
            x: field.x
            width: field.width
            height: parent.height
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
            visible: field.text === "" && field.preeditText === ""
            text: qsTr("Titre ou fichier")
            textFormat: Text.PlainText
            color: Theme.inkFaint
            font: field.font
            Accessible.ignored: true
        }

        Pressable {
            id: erase
            objectName: "erase"
            anchors.right: parent.right
            width: Theme.buttonSize
            height: Theme.buttonSize
            visible: field.text !== ""
            label: qsTr("Effacer la recherche")
            onClicked: {
                field.clear();
                field.forceActiveFocus();
            }

            Icon {
                anchors.centerIn: parent
                name: "close"
                color: erase.hovered ? Theme.ink : Theme.inkSoft
            }

            FocusRing {
                control: erase
                anchors.margins: 4
                around: erase.height / 2
            }
        }
    }
}
