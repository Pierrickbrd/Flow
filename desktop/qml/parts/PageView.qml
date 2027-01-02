import QtQuick
import Flow

// What a page shows, run under the header by the wheel, and by the keyboard from row to row.
Flickable {
    id: view

    // The rows the keyboard goes to, from top to bottom: those shown.
    property var stops: []
    // The one that is seen with the very top of the page.
    property Item crown
    // The row the keyboard was on last: it may come back to it, from the player or another
    // window, without the page moving. None to have it shown again.
    property Item last
    // Whether the row of the keyboard was in the window when the page last moved.
    property bool inSight: false

    // Where the page stands, or is going.
    readonly property real bound: glide.running ? glide.to : contentY

    // The row the keyboard is on, or comes back to.
    function held() {
        return view.stops.find(row => row.focus);
    }

    // By the top of its cards: a row may be taller than the window.
    function stands() {
        const row = view.held();
        const y = row ? row.mapToItem(view.contentItem, 0, Math.min(row.height / 2, 150)).y - view.contentY : 0;
        return y > 80 && y < view.height;
    }

    // What came above this row does not push it out of the window.
    function hold() {
        const row = view.held();
        if (row && view.inSight && !view.stands())
            view.reveal(row);
    }

    function open() {
        return view.stops.filter(row => row.visible);
    }

    // To the row above or below, or else half a window further; false at the end of the page.
    function step(by) {
        if (!view.visible)
            return false;
        const open = view.open();
        const at = open.findIndex(row => row.activeFocus);
        const to = at < 0 && by < 0 ? undefined : open[at + by];
        if (!to)
            return view.glideTo(view.bound + by * view.height / 2);
        to.forceActiveFocus();
        return true;
    }

    // The row that had the keyboard may be gone: the next one takes it, or else the last.
    function settle() {
        // Hidden, no row is there to take it: once back.
        if (!view.visible)
            return;
        const open = view.open();
        const at = view.stops.findIndex(row => row.focus);
        const to = open.find(row => view.stops.indexOf(row) >= at) ?? open[open.length - 1];
        if (!to || to.focus)
            return;
        // Nobody asked to go there: the page does not move.
        view.last = to;
        to.focus = true;
        view.inSight = view.stands();
    }

    // The keyboard is on this row, and on this part of it.
    function arrive(row, part = row) {
        if (row === view.last)
            return;
        view.last = row;
        view.reveal(part);
        view.inSight = view.stands();
    }

    // As far as the page goes; false when it is there.
    function glideTo(place) {
        const was = view.bound;
        glide.stop();
        glide.to = Math.max(0, Math.min(place, view.contentHeight - view.height));
        if (glide.to !== view.contentY)
            glide.start();
        return glide.to !== was;
    }

    // Moves the page at once.
    function shift(by) {
        glide.stop();
        view.contentY += by;
    }

    // Brings a part of the page between the header and the bottom of the window.
    function reveal(part) {
        const y = part.mapToItem(view.contentItem, 0, 0).y;
        // The first cards are seen with the title over them.
        const top = part === view.crown || y - 104 < Theme.section ? 0 : y - 104;
        const bottom = part === view.crown ? 0 : y + part.height + Theme.gutter - view.height;
        view.glideTo(Math.min(Math.max(view.contentY, bottom), top));
    }

    // Shows a part the page has run past, or is not yet at; false when its middle is in sight.
    function recover(part) {
        const middle = part.mapToItem(view.contentItem, 0, part.height / 2).y - view.bound;
        if (middle > 80 && middle < view.height)
            return false;
        view.reveal(part);
        return true;
    }

    // To the very top, at once.
    function rewind() {
        glide.stop();
        view.contentY = 0;
        view.last = null;
    }

    boundsBehavior: Flickable.StopAtBounds
    onMovementStarted: glide.stop()
    onContentYChanged: view.inSight = view.stands()
    // Once all the rows have taken their place.
    onContentHeightChanged: Qt.callLater(view.hold)
    // Once the rows have taken in what the page is given.
    onVisibleChanged: Qt.callLater(view.settle)

    NumberAnimation {
        id: glide
        target: view
        property: "contentY"
        duration: 200
        easing.type: Easing.OutCubic
    }
}
