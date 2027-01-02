import QtQuick
import Flow

// The title of a section.
Text {
    height: 26
    verticalAlignment: Text.AlignVCenter
    elide: Text.ElideRight
    textFormat: Text.PlainText
    color: Theme.ink
    font.family: Theme.titleFont
    font.pixelSize: Theme.headingSize
    font.weight: Font.Bold
    Accessible.role: Accessible.Heading
    Accessible.name: text
}
