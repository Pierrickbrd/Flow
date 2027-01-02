import QtQuick
import Flow

// A small cross, without a ground or an outline.
Pressable {
    id: cross

    width: Theme.buttonSize
    height: Theme.buttonSize

    Icon {
        anchors.centerIn: parent
        name: "close"
        color: cross.hovered ? Theme.ink : Theme.inkSoft
    }

    FocusRing {
        control: cross
        anchors.margins: 4
        around: cross.height / 2
    }
}
