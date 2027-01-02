import QtQuick
import Flow

// Shows where the keyboard is: a line around its parent, a little apart from it.
Rectangle {
    id: ring

    required property Item control
    property real around: Theme.radius

    objectName: "ring"
    anchors.fill: parent
    anchors.margins: -5
    visible: ring.control.activeFocus
    radius: ring.around + 5
    color: "transparent"
    border.color: Theme.accent
    border.width: 2
}
