pragma ComponentBehavior: Bound

import QtQuick
import Flow

// The wide picture at the top of a page, shaded where the header and the words stand over it.
Picture {
    id: backdrop

    // How far the shade runs from the left in a window of 1440, and up from the bottom.
    required property int across
    required property int rise

    radius: 0

    component Veil: Rectangle {
        id: veil

        property bool sideways: false
        property real first: 0
        property real last: 0

        gradient: Gradient {
            orientation: veil.sideways ? Gradient.Horizontal : Gradient.Vertical
            GradientStop {
                position: 0
                color: Qt.alpha(Theme.paper, veil.first)
            }
            GradientStop {
                position: 1
                color: Qt.alpha(Theme.paper, veil.last)
            }
        }
    }

    Veil {
        width: parent.width * backdrop.across / 1440
        height: parent.height
        sideways: true
        first: 0.94
    }

    Veil {
        anchors.bottom: parent.bottom
        width: parent.width
        height: backdrop.rise
        last: 1
    }

    Veil {
        width: parent.width
        height: 110
        first: 0.8
    }
}
