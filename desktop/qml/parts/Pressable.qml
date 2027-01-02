import QtQuick
import Flow

// What every button and card answers to: the pointer, Enter and Space, a screen reader.
Item {
    id: control

    signal clicked()

    // What a screen reader says.
    property string label
    // False for what is shown and does nothing.
    property bool pressable: true
    readonly property bool hovered: area.containsMouse

    // What is hidden may still have the keyboard.
    function press() {
        if (control.pressable && control.visible)
            control.clicked();
    }

    // The page it is in may have left it behind: a key then only brings it back in sight.
    function recover() {
        let page = control.parent;
        while (page && !(page instanceof PageView))
            page = page.parent;
        return (page as PageView)?.recover(control) ?? false;
    }

    activeFocusOnTab: true
    Accessible.role: control.pressable ? Accessible.Button : Accessible.StaticText
    Accessible.name: control.label
    Accessible.focusable: true
    Accessible.onPressAction: control.press()
    Keys.onPressed: event => {
        if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space)
            return;
        event.accepted = true;
        if (!event.isAutoRepeat && !control.recover())
            control.press();
    }

    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: control.pressable ? Qt.PointingHandCursor : Qt.ArrowCursor
        onClicked: control.press()
    }
}
