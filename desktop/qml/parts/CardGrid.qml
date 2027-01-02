import QtQuick

// Cards line after line in a page, which runs them. As tall as the window at most, and always in
// it: only the cards in sight are built, and it runs with the page, never by itself.
FocusScope {
    id: body

    // Up, from the first line.
    signal outAbove()

    required property PageView view
    // Where it begins in the page.
    required property real start
    required property int columns
    required property real lineHeight
    // What names a card, which keeps the keyboard while it is among the new ones.
    property string key: "id"
    property var cards: []
    property alias delegate: grid.delegate
    readonly property int cardWidth: grid.cellWidth - Theme.gutter
    property alias name: grid.objectName

    // How far the page has run past its beginning.
    readonly property real past: Math.max(0, Math.min(view.contentY - start, height - grid.height))

    // Other cards, or the same read again; from the first when they are `anew`.
    function show(cards, anew) {
        const index = grid.currentIndex;
        const was = body.cards[index]?.[body.key];
        grid.renewing = true;
        body.cards = cards;
        grid.forceLayout();
        const at = anew ? 0 : cards.findIndex(card => card[body.key] === was);
        grid.currentIndex = at >= 0 ? at : Math.max(0, Math.min(index, cards.length - 1));
        grid.renewing = false;
    }

    // The wheel left the current card behind: one in sight takes its place.
    function follow() {
        const row = Math.floor(grid.currentIndex / body.columns);
        const run = body.view.contentY - body.start;
        const first = Math.ceil((run + 80) / grid.cellHeight);
        const last = Math.floor((run + body.view.height + Theme.section) / grid.cellHeight) - 1;
        const to = Math.max(0, Math.min(Math.max(first, Math.min(row, last)), Math.ceil(grid.count / body.columns) - 1));
        if (to === row || grid.count === 0)
            return;
        grid.renewing = true;
        grid.currentIndex = Math.min(grid.currentIndex + (to - row) * body.columns, grid.count - 1);
        grid.renewing = false;
    }

    implicitHeight: cards.length > 0 ? Math.ceil(cards.length / columns) * grid.cellHeight - Theme.section : 0
    onActiveFocusChanged: {
        if (body.activeFocus)
            body.view.arrive(body, grid.currentItem ?? body);
    }

    GridView {
        id: grid

        property bool renewing: false

        y: body.past
        // A pixel more: a division must not lose the last column.
        width: body.columns * cellWidth + 1
        height: Math.min(body.height, body.view.height)
        cellWidth: Math.floor((body.width + Theme.gutter) / body.columns)
        cellHeight: body.lineHeight + Theme.section
        interactive: false
        focus: true
        keyNavigationEnabled: true
        highlightFollowsCurrentItem: false
        activeFocusOnTab: true
        // A number: the cards that stay are not built again when the answer changes.
        model: body.cards.length
        // Whatever moved one of the two, they go together.
        onYChanged: contentY = y
        onContentYChanged: contentY = y
        onCurrentIndexChanged: {
            if (grid.activeFocus && !grid.renewing)
                body.view.reveal(grid.currentItem);
        }
        // From past the end of the last line, to its last card.
        Keys.onDownPressed: event => {
            const line = Math.floor(grid.currentIndex / body.columns);
            event.accepted = grid.currentIndex + body.columns >= grid.count && line < Math.floor((grid.count - 1) / body.columns);
            if (event.accepted)
                grid.currentIndex = grid.count - 1;
        }
        // Out of its first line.
        Keys.onUpPressed: event => {
            event.accepted = grid.currentIndex < body.columns;
            if (event.accepted)
                body.outAbove();
        }
    }

    Connections {
        target: body.view
        function onMovementEnded() {
            body.follow();
        }
    }
}
