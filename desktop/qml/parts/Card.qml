import QtQuick
import Flow

// A picture, its title and what is under it, as one button. Poster and WideCard give it its shape.
Pressable {
    id: card

    property url image
    required property string title
    property string subtitle
    // Two lines at most, under the subtitle.
    property string summary
    property string mention
    // From 0 to 1; no line at 0.
    property real progress: 0
    property bool seen: false
    // Not on the disk: grey, and a click does nothing.
    property bool absent: false
    // A click plays, rather than opening a page: shown under the pointer.
    property bool plays: false
    // Height over width.
    required property real ratio

    readonly property bool lit: card.pressable && (card.hovered || card.activeFocus)

    label: card.title
    pressable: !card.absent
    // A list is one stop, and its arrows go from card to card.
    activeFocusOnTab: !ListView.view && !GridView.view
    Accessible.description: [card.subtitle, card.mention, card.summary].filter(said => said !== "").join(", ")
    implicitHeight: words.y + words.height

    Picture {
        id: picture
        width: parent.width
        height: Math.round(width * card.ratio)
        source: card.image
        title: card.title
        grey: card.absent
        scale: card.lit ? 1.03 : 1

        Behavior on scale {
            NumberAnimation {
                duration: 120
            }
        }

        Rectangle {
            anchors.fill: parent
            visible: card.seen
            color: Qt.alpha(Theme.paper, 0.22)
        }

        Rectangle {
            anchors.fill: parent
            visible: card.plays && card.lit
            color: Qt.rgba(0, 0, 0, 0.4)

            Icon {
                objectName: "play"
                anchors.centerIn: parent
                name: "play_arrow"
                size: 40
                color: Theme.accent
            }
        }

        // The mention is read on any picture.
        Rectangle {
            objectName: "shade"
            anchors.bottom: parent.bottom
            width: parent.width
            height: 72
            visible: card.mention !== "" || line.visible
            gradient: Gradient {
                GradientStop {
                    position: 0
                    color: "#00000000"
                }
                GradientStop {
                    position: 1
                    color: "#d9000000"
                }
            }
        }

        ProgressLine {
            id: line
            objectName: "progress"
            x: 12
            y: parent.height - height - 12
            width: parent.width - 24
            visible: card.progress > 0
            value: card.progress
        }

        Mention {
            x: 12
            y: parent.height - height - (line.visible ? 18 : 12)
            width: parent.width - 24
            horizontalAlignment: Text.AlignRight
            elide: Text.ElideRight
            text: card.mention
        }
    }

    FocusRing {
        parent: picture
        control: card
    }

    Column {
        id: words
        y: picture.height + Theme.pictureGap
        width: parent.width
        spacing: Theme.lineGap

        Text {
            width: parent.width
            height: 20
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
            text: card.title
            textFormat: Text.PlainText
            maximumLineCount: 1
            color: Theme.ink
            font.family: Theme.textFont
            font.pixelSize: Theme.textSize
            font.weight: Font.DemiBold
        }

        // Its line is kept when there is nothing to write: the cards of a row end together.
        Text {
            width: parent.width
            height: 18
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
            text: card.subtitle
            textFormat: Text.PlainText
            maximumLineCount: 1
            color: Theme.inkSoft
            font.family: Theme.textFont
            font.pixelSize: Theme.smallSize
        }

        Text {
            width: parent.width
            visible: card.summary !== ""
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
            lineHeightMode: Text.FixedHeight
            lineHeight: 18
            text: card.summary
            textFormat: Text.PlainText
            color: Theme.inkSoft
            font.family: Theme.textFont
            font.pixelSize: Theme.smallSize
        }
    }
}
