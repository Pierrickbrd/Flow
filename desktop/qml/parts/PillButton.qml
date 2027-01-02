import QtQuick
import Flow

// A button with a word, the main one of its screen in the accent colour.
Pressable {
    id: button

    required property string text
    // A name for Icon; none by default.
    property string icon
    property bool primary: false

    readonly property color fill: button.primary ? Theme.accent : Theme.wash
    readonly property color written: button.primary ? Theme.inkOnAccent : Theme.ink

    label: button.text
    implicitWidth: content.width + (button.icon === "" ? 48 : 46)
    implicitHeight: Theme.buttonSize
    opacity: button.pressable ? 1 : 0.5

    Rectangle {
        anchors.fill: parent
        radius: height / 2
        color: button.hovered ? Qt.lighter(button.fill, 1.2) : button.fill
    }

    FocusRing {
        control: button
        around: button.height / 2
    }

    Row {
        id: content
        x: button.icon === "" ? 24 : 22
        anchors.verticalCenter: parent.verticalCenter
        spacing: 10

        // The drawings are wider than the place the mock-up gives them.
        Item {
            visible: button.icon !== ""
            width: 18
            height: 20

            Icon {
                anchors.centerIn: parent
                name: button.icon
                size: button.icon === "play_arrow" ? 24 : 20
                color: button.written
            }
        }

        Text {
            height: 20
            verticalAlignment: Text.AlignVCenter
            text: button.text
            textFormat: Text.PlainText
            color: button.written
            font.family: Theme.textFont
            font.pixelSize: Theme.textSize
            font.weight: Font.DemiBold
        }
    }
}
