import QtQuick
import Flow

// What a screen has to say in the place of what it shows; nothing when there is nothing to say.
Text {
    textFormat: Text.PlainText
    horizontalAlignment: Text.AlignHCenter
    wrapMode: Text.Wrap
    maximumLineCount: 6
    elide: Text.ElideRight
    visible: text !== ""
    color: Theme.ink
    font.family: Theme.textFont
    font.pixelSize: 16
}
