pragma ComponentBehavior: Bound

import QtQuick
import Qt5Compat.GraphicalEffects
import Flow

// A picture of the server cut to its rounding, and its title written in its place until it is
// there. What is declared inside is laid over it, and cut with it.
Item {
    id: picture

    property url source
    property string title
    property real radius: Theme.radius
    property bool grey: false
    // The server may not have it yet: it is asked for again after this, in milliseconds.
    property int retryTime: 30000
    readonly property bool failed: image.status === Image.Error
    property bool asking: true
    // False for one that is relayed: what comes later under its name is larger.
    property alias cache: image.cache

    default property alias over: content.data

    Item {
        id: content
        anchors.fill: parent
        // `clip` cuts to the rectangle, never to its rounding, and MultiEffect came after Qt 6.4.
        layer.enabled: true
        layer.effect: OpacityMask {
            maskSource: mask
        }

        Rectangle {
            anchors.fill: parent
            color: Theme.raised
        }

        Text {
            objectName: "fallback"
            anchors.fill: parent
            anchors.margins: Theme.pictureGap
            visible: image.status !== Image.Ready
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            wrapMode: Text.Wrap
            elide: Text.ElideRight
            text: picture.title
            textFormat: Text.PlainText
            color: Theme.inkSoft
            font.family: Theme.textFont
            font.pixelSize: Theme.textSize
            font.weight: Font.DemiBold
        }

        Image {
            id: image
            anchors.fill: parent
            source: picture.asking ? picture.source : ""
            fillMode: Image.PreserveAspectCrop
            asynchronous: true
            // Drawn at a third of its size, a poster would shimmer.
            mipmap: true
            layer.enabled: picture.grey
            layer.effect: Desaturate {
                desaturation: 1
            }
        }
    }

    Rectangle {
        id: mask
        anchors.fill: parent
        radius: picture.radius
        visible: false
    }

    Timer {
        interval: picture.retryTime
        running: picture.failed && picture.visible
        onTriggered: {
            picture.asking = false;
            picture.asking = true;
        }
    }
}
