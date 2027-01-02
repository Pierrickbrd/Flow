pragma ComponentBehavior: Bound

import QtQuick
import Flow

// What Flow is made with, and the mention TMDB asks for: here and nowhere else.
FocusScope {
    id: page

    // Nothing here is for the keyboard, which stays in the header.
    readonly property bool enterable: false

    component Line: Text {
        width: Math.min(640, page.width - 2 * Theme.margin)
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
        color: Theme.inkSoft
        font.family: Theme.textFont
        font.pixelSize: Theme.textSize
    }

    Column {
        x: Theme.margin
        y: 104
        spacing: Theme.pictureGap

        Heading {
            height: 36
            text: qsTr("À propos")
            font.pixelSize: Theme.brandSize
        }

        Line {
            text: qsTr("Flow, version %1").arg(Qt.application.version)
        }

        Item {
            width: 1
            height: Theme.gutter
        }

        Heading {
            text: qsTr("Titres, résumés et images")
        }

        Image {
            objectName: "tmdb"
            width: 120
            height: 51
            source: "tmdb.svg"
            sourceSize: Qt.size(240, 103)
            fillMode: Image.PreserveAspectFit
            Accessible.role: Accessible.Graphic
            Accessible.name: "TMDB"
        }

        // In the very words TMDB asks for: not to be translated.
        Line {
            text: "This product uses TMDB and the TMDB APIs but is not endorsed, certified, or otherwise approved by TMDB"
        }

        Item {
            width: 1
            height: Theme.gutter
        }

        Heading {
            text: qsTr("Polices")
        }

        Line {
            text: qsTr("Barlow Condensed et Inter : SIL Open Font License 1.1. Material Icons Round : Apache License 2.0.")
        }
    }
}
