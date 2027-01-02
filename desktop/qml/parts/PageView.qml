import QtQuick

// What a page shows, run under the header by the wheel, and by the keyboard from row to row.
Flickable {
    id: view

    // The rows the keyboard goes to, from top to bottom: those shown, or whose `canStop` says so.
    property var stops: []
    // The one that is seen with the very top of the page.
    property Item crown
    // The row the keyboard was on last: it may come back to it, from the player or another
    // window, without the page moving. None to have it shown again.
    property Item last

    function open() {
        return view.stops.filter(row => row.canStop ?? row.visible);
    }

    // To the row above or below; false when there is none.
    function step(by) {
        const open = view.open();
        const at = open.findIndex(row => row.activeFocus);
        const to = at < 0 && by < 0 ? undefined : open[at + by];
        to?.forceActiveFocus();
        return to !== undefined;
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
    }

    // The keyboard is on this row, and on this part of it.
    function arrive(row, part = row) {
        if (row === view.last)
            return;
        view.last = row;
        view.reveal(part);
    }

    // Moves the page at once.
    function shift(by) {
        glide.stop();
        view.contentY += by;
    }

    // Brings a part of the page between the header and the bottom of the window.
    function reveal(part) {
        const y = part.mapToItem(view.contentItem, 0, 0).y;
        const top = part === view.crown ? 0 : y - 104;
        const bottom = part === view.crown ? 0 : y + part.height + Theme.gutter - view.height;
        const place = Math.min(Math.max(view.contentY, bottom), top);
        glide.stop();
        glide.to = Math.max(0, Math.min(place, view.contentHeight - view.height));
        glide.start();
    }

    // To the very top, at once.
    function rewind() {
        glide.stop();
        view.contentY = 0;
        view.last = null;
    }

    boundsBehavior: Flickable.StopAtBounds
    onMovementStarted: glide.stop()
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
