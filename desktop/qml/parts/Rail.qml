import QtQuick

// A titled row that runs from one side of the window to the other, and shows when it goes on.
// Nothing at all when it is empty.
FocusScope {
    id: rail

    required property string title
    property alias model: list.model
    property alias delegate: list.delegate
    // Of the delegates, all of one size: the arrow stands at its middle.
    required property real pictureHeight

    visible: list.count > 0
    implicitHeight: list.y + list.height

    // By as many as are seen whole: the first that was cut comes first.
    function goOn() {
        const step = list.currentItem.width + list.spacing;
        const whole = Math.max(1, Math.floor((list.width - 2 * Theme.margin + list.spacing) / step));
        const from = slide.running ? slide.to : list.contentX;
        slide.stop();
        slide.to = Math.min(from + whole * step, list.end);
        slide.start();
    }

    Text {
        x: Theme.margin
        width: parent.width - 2 * Theme.margin
        height: 26
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
        text: rail.title
        textFormat: Text.PlainText
        color: Theme.ink
        font.family: Theme.titleFont
        font.pixelSize: Theme.headingSize
        font.weight: Font.Bold
        Accessible.role: Accessible.Heading
        Accessible.name: rail.title
    }

    ListView {
        id: list

        // Where the last one stands against the margin.
        readonly property real end: originX + contentWidth + rightMargin - width
        readonly property bool goesOn: contentX < end - 1

        objectName: "list"
        y: 26 + 16
        width: parent.width
        // There is always a current one, built whatever is in sight.
        height: currentItem ? currentItem.height : 0
        leftMargin: Theme.margin
        rightMargin: Theme.margin
        spacing: Theme.gutter
        orientation: ListView.Horizontal
        boundsBehavior: Flickable.StopAtBounds
        focus: true
        activeFocusOnTab: true
        highlightMoveDuration: 200
        highlightRangeMode: ListView.ApplyRange
        preferredHighlightBegin: Theme.margin
        preferredHighlightEnd: width - Theme.margin
        onDraggingChanged: slide.stop()

        NumberAnimation {
            id: slide
            target: list
            property: "contentX"
            duration: 300
            easing.type: Easing.OutCubic
        }
    }

    Rectangle {
        objectName: "fade"
        anchors.right: parent.right
        y: list.y
        width: 225
        height: list.height
        visible: list.goesOn
        gradient: Gradient {
            orientation: Gradient.Horizontal
            GradientStop {
                position: 0
                color: Qt.alpha(Theme.paper, 0)
            }
            GradientStop {
                position: 0.5
                color: Qt.alpha(Theme.paper, 0.4)
            }
            GradientStop {
                position: 1
                color: Qt.alpha(Theme.paper, 0.92)
            }
        }
    }

    IconButton {
        objectName: "arrow"
        x: parent.width - Theme.margin - width
        y: list.y + (rail.pictureHeight - height) / 2
        visible: list.goesOn
        icon: "chevron_right"
        iconSize: 28
        name: "Suite de « " + rail.title + " »"
        // The keyboard walks the row itself.
        activeFocusOnTab: false
        onClicked: rail.goOn()
    }
}
