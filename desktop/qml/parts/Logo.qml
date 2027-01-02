pragma ComponentBehavior: Bound

import QtQuick
import Flow

// The title of a work as it is drawn, or written until its logo is there.
Item {
    id: logo

    property url source
    required property string title
    // The server may not have it yet: it is asked for again after this, in milliseconds.
    property int retryTime: 30000
    property bool asking: true
    readonly property bool drawn: image.status === Image.Ready

    implicitWidth: 520
    implicitHeight: logo.drawn ? image.height : written.height
    Accessible.role: Accessible.Heading
    Accessible.name: logo.title

    Image {
        id: image

        // At most, and never larger than it is.
        readonly property real shrink: Math.min(1, 320 / implicitWidth, 160 / implicitHeight)

        objectName: "logo"
        visible: logo.drawn
        width: logo.drawn ? implicitWidth * shrink : 0
        height: logo.drawn ? implicitHeight * shrink : 0
        source: logo.asking ? logo.source : ""
        asynchronous: true
        mipmap: true
    }

    Text {
        id: written
        visible: !logo.drawn
        width: parent.width
        wrapMode: Text.Wrap
        maximumLineCount: 2
        elide: Text.ElideRight
        text: logo.title
        textFormat: Text.PlainText
        color: Theme.ink
        font.family: Theme.titleFont
        font.pixelSize: 56
        font.weight: Font.Bold
        Accessible.ignored: true
    }

    Timer {
        interval: logo.retryTime
        running: image.status === Image.Error && logo.visible
        onTriggered: {
            logo.asking = false;
            logo.asking = true;
        }
    }
}
