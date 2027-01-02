import QtQuick
import Flow

// A round button with a drawing alone; `name` is what it does, said and never shown.
Pressable {
    id: button

    required property string icon
    required property string name
    property int iconSize: 22

    label: button.name
    implicitWidth: Theme.buttonSize
    implicitHeight: Theme.buttonSize

    Rectangle {
        anchors.fill: parent
        radius: height / 2
        color: button.hovered ? Qt.lighter(Theme.wash, 1.6) : Theme.wash
    }

    FocusRing {
        control: button
        around: button.height / 2
    }

    Icon {
        anchors.centerIn: parent
        name: button.icon
        size: button.iconSize
    }
}
