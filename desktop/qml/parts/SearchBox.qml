import QtQuick
import Flow

// A field to write what is sought in, with its magnifier and the cross that empties it.
FocusScope {
    id: box

    // Enter.
    signal entered()

    property alias text: field.text
    // What a screen reader says, and what is written in the field while it is empty.
    required property string label
    property string hint
    property alias name: field.objectName
    property alias radius: ground.radius
    property alias color: ground.color

    function clear() {
        field.clear();
    }

    height: Theme.buttonSize

    Rectangle {
        id: ground
        anchors.fill: parent
        color: Theme.surface
        border.color: Theme.accent
        border.width: field.activeFocus ? 2 : 0
    }

    Icon {
        x: 14
        anchors.verticalCenter: parent.verticalCenter
        name: "search"
        color: field.activeFocus ? Theme.ink : Theme.inkSoft
    }

    TextInput {
        id: field
        focus: true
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
        Accessible.name: box.label
        onAccepted: box.entered()
    }

    Text {
        x: field.x
        width: field.width
        height: parent.height
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
        visible: field.text === "" && field.preeditText === ""
        text: box.hint
        textFormat: Text.PlainText
        color: Theme.inkFaint
        font: field.font
        Accessible.ignored: true
    }

    Cross {
        id: erase
        objectName: "erase"
        anchors.right: parent.right
        visible: field.text !== ""
        label: qsTr("Effacer la recherche")
        onClicked: {
            field.clear();
            field.forceActiveFocus();
        }
    }
}
