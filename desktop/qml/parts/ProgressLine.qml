import QtQuick
import Flow

// How far a video is, from 0 to 1.
Rectangle {
    id: line

    property real value: 0
    // Read by a screen reader, with the value.
    readonly property real minimumValue: 0
    readonly property real maximumValue: 1

    implicitHeight: 4
    radius: height / 2
    color: Theme.rule
    Accessible.role: Accessible.ProgressBar
    Accessible.name: qsTr("Progression")

    Rectangle {
        width: parent.width * Math.max(0, Math.min(1, line.value))
        height: parent.height
        radius: parent.radius
        color: Theme.accent
    }
}
