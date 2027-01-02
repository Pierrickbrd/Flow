import QtQuick

// A titled row that runs from one side of the window to the other, and shows when it goes on.
// Nothing at all when it is empty.
FocusScope {
    id: rail

    required property string title
    // What is shown, a list or a number. Replaced, the row keeps its place, and its current card
    // as long as `key`, which names one of them, is still there.
    property var model
    property string key: "id"
    property alias delegate: list.delegate
    // Of the delegates, all of one size: the arrow stands at its middle.
    required property real pictureHeight

    visible: list.count > 0
    implicitHeight: list.y + list.height

    onModelChanged: {
        const was = list.model?.[list.currentIndex]?.[rail.key];
        const index = list.currentIndex;
        const place = list.bound;
        slide.stop();
        // Array.from: under Qt 6.4, a list assigned as it is may stay a view of another's.
        list.model = typeof rail.model === "object" ? Array.from(rail.model) : rail.model;
        list.forceLayout();
        const at = was === undefined ? -1 : list.model.findIndex(one => one[rail.key] === was);
        list.contentX = Math.max(-list.leftMargin, Math.min(place, list.end));
        list.currentIndex = at >= 0 ? at : Math.max(0, Math.min(index, list.count - 1));
        list.reveal();
    }

    // By as many as are seen whole: the first that was cut comes first.
    function goOn() {
        const step = list.currentItem.width + list.spacing;
        const whole = Math.max(1, Math.floor((list.width - 2 * Theme.margin + list.spacing) / step));
        list.slideTo(Math.min(list.bound + whole * step, list.end));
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
        // Where it stands, or is going.
        readonly property real bound: slide.running ? slide.to : contentX

        function slideTo(place) {
            slide.stop();
            slide.to = place;
            slide.start();
        }

        // Brings the current card whole between the margins.
        function reveal() {
            if (!currentItem)
                return;
            const from = bound;
            const place = Math.min(Math.max(from, currentItem.x + currentItem.width + rightMargin - width),
                                   currentItem.x - leftMargin);
            if (place !== from)
                slideTo(place);
        }

        // Tab and the arrows go on from what is seen: the nearest card seen whole.
        function follow() {
            if (!currentItem)
                return;
            const step = currentItem.width + spacing;
            const before = (contentX + leftMargin - currentItem.x) / step;
            const after = (currentItem.x + currentItem.width - contentX - width + rightMargin) / step;
            // A hundredth of a card: places are not whole numbers.
            const moved = before > 0.01 ? Math.ceil(before - 0.01) : after > 0.01 ? -Math.ceil(after - 0.01) : 0;
            if (moved !== 0)
                currentIndex = Math.max(0, Math.min(currentIndex + moved, count - 1));
        }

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
        // The view would run back after its highlight when the arrow or a drag moved it.
        highlightFollowsCurrentItem: false
        onCurrentIndexChanged: reveal()
        onDraggingChanged: slide.stop()
        onMovementEnded: follow()

        NumberAnimation {
            id: slide
            target: list
            property: "contentX"
            duration: 300
            easing.type: Easing.OutCubic
            onFinished: list.follow()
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
