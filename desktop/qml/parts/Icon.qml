import QtQuick
import Flow

// A drawing of Material Icons Round, by its name there ("play_arrow").
Text {
    id: icon

    required property string name
    property int size: 20

    text: icon.name
    textFormat: Text.PlainText
    color: Theme.ink
    font.family: Theme.iconFont
    font.pixelSize: icon.size
    // The button it is on says what it does.
    Accessible.ignored: true
}
