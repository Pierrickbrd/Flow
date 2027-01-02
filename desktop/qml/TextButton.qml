import QtQuick
import Flow

// A word one can click. The keyboard has its own way to what it does, on the screen it is on.
Text {
    id: button

    signal clicked()

    textFormat: Text.PlainText
    color: area.containsMouse ? "#e5ebea" : "#0cb5bc"
    font.pixelSize: 16
    Accessible.role: Accessible.Button
    Accessible.name: button.text
    Accessible.onPressAction: button.clicked()

    MouseArea {
        id: area
        anchors.fill: parent
        anchors.margins: -8
        hoverEnabled: true
        onClicked: button.clicked()
    }
}
