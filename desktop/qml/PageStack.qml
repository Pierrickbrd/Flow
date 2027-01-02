import QtQuick

// Pages one over the other: the last is shown and has the keyboard, those under it keep their
// place. What is declared inside is the first, and always there.
FocusScope {
    id: stack

    property var pages: []
    readonly property int depth: pages.length

    default property alias first: bottom.data

    function push(component) {
        stack.settle(stack.pages.concat(component.createObject(stack)));
    }

    function pop() {
        const left = stack.pages[stack.depth - 1];
        stack.settle(stack.pages.slice(0, -1));
        left.destroy();
    }

    function settle(pages) {
        stack.pages = pages;
        pages.forEach((page, index) => page.visible = index === pages.length - 1);
        (pages[pages.length - 1] ?? bottom).forceActiveFocus();
    }

    FocusScope {
        id: bottom
        anchors.fill: parent
        visible: stack.depth === 0
        focus: true
    }
}
