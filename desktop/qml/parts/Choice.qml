pragma ComponentBehavior: Bound

import QtQuick
import Qt5Compat.GraphicalEffects
import Flow

// A pill that opens a menu, of which one line holds. `label` is what is chosen there, for a
// screen reader.
Pressable {
    id: choice

    signal chosen(string value)

    required property string text
    // The lines of the menu, each with its `name`, its `value` and maybe a `note` on the right,
    // and the value that holds.
    property var lines: []
    property string value
    // Another line than the usual one holds.
    property bool narrows: false
    property int menuWidth: 240

    readonly property bool open: menu.visible

    function show() {
        menu.place();
        menu.visible = true;
        list.currentIndex = Math.max(0, choice.lines.findIndex(line => line.value === choice.value));
        list.positionViewAtIndex(list.currentIndex, ListView.Contain);
        list.forceActiveFocus();
    }

    function close() {
        if (!menu.visible)
            return;
        menu.visible = false;
        choice.forceActiveFocus();
    }

    implicitWidth: word.width + 56
    implicitHeight: 38
    Accessible.description: choice.lines.find(line => line.value === choice.value)?.name ?? choice.value
    onClicked: choice.show()

    Rectangle {
        anchors.fill: parent
        radius: height / 2
        color: choice.narrows ? Theme.wash : choice.hovered || choice.open ? Theme.raised : Theme.surface
    }

    FocusRing {
        control: choice
        around: choice.height / 2
    }

    Text {
        id: word
        x: 18
        width: Math.min(implicitWidth, 200)
        height: parent.height
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
        text: choice.text
        textFormat: Text.PlainText
        color: choice.narrows ? Theme.accent : Theme.ink
        font.family: Theme.textFont
        font.pixelSize: Theme.textSize
        font.weight: Font.DemiBold
    }

    Icon {
        x: word.x + word.width + 10
        anchors.verticalCenter: parent.verticalCenter
        name: "expand_more"
        size: 14
        color: word.color
    }

    // Over the whole window, which it keeps from the pointer until it is closed.
    FocusScope {
        id: menu

        // Under the pill, or above it where there is more room.
        function place() {
            const at = choice.mapToItem(menu, 0, 0);
            const wanted = choice.lines.length * 40 + 16;
            const under = menu.height - at.y - choice.height - 8 - Theme.gutter;
            const above = at.y - 8 - Theme.gutter;
            const below = wanted <= under || under >= above;
            sheet.height = Math.min(wanted, below ? under : above);
            sheet.y = below ? at.y + choice.height + 8 : at.y - 8 - sheet.height;
            // From the right side of the pill when the window ends there.
            sheet.x = at.x + sheet.width + Theme.margin <= menu.width ? at.x : at.x + choice.width - sheet.width;
        }

        objectName: "menu"
        parent: choice.Window.contentItem
        anchors.fill: parent
        visible: false
        onWidthChanged: choice.close()
        onHeightChanged: choice.close()
        Keys.onEscapePressed: choice.close()
        Keys.onTabPressed: choice.close()
        Keys.onBacktabPressed: choice.close()

        MouseArea {
            anchors.fill: parent
            hoverEnabled: true
            onClicked: choice.close()
            onWheel: wheel => wheel.accepted = true
        }

        Rectangle {
            id: sheet
            width: choice.menuWidth
            radius: Theme.radius
            color: Theme.surface
            layer.enabled: true
            layer.effect: DropShadow {
                transparentBorder: true
                verticalOffset: 8
                radius: 24
                samples: 49
                color: "#80000000"
            }

            // A click between two lines chooses nothing and leaves the menu there.
            MouseArea {
                anchors.fill: parent
            }
        }

        ListView {
            id: list
            objectName: "lines"
            x: sheet.x + 8
            y: sheet.y + 10
            width: sheet.width - 16
            height: sheet.height - 20
            clip: true
            focus: true
            spacing: 4
            boundsBehavior: Flickable.StopAtBounds
            highlightMoveDuration: 0
            model: choice.lines
            Accessible.role: Accessible.PopupMenu
            Accessible.name: choice.label

            delegate: Pressable {
                id: line

                required property var modelData
                readonly property bool holds: modelData.value === choice.value

                width: ListView.view.width
                height: 36
                label: modelData.name
                Accessible.description: note.text
                activeFocusOnTab: false
                Accessible.role: Accessible.MenuItem
                Accessible.checkable: true
                Accessible.checked: line.holds
                onClicked: {
                    choice.close();
                    if (!line.holds)
                        choice.chosen(line.modelData.value);
                }

                Rectangle {
                    anchors.fill: parent
                    radius: 8
                    color: line.holds ? Theme.wash : Theme.raised
                    border.color: Theme.accent
                    border.width: line.activeFocus && !line.holds ? 1 : 0
                    visible: line.holds || line.hovered || line.activeFocus
                }

                Text {
                    x: 12
                    width: parent.width - 48 - (note.text === "" ? 0 : note.width + 12)
                    height: parent.height
                    verticalAlignment: Text.AlignVCenter
                    elide: Text.ElideRight
                    text: line.label
                    textFormat: Text.PlainText
                    color: line.holds ? Theme.accent : Theme.ink
                    font.family: Theme.textFont
                    font.pixelSize: 14
                    font.weight: line.holds ? Font.DemiBold : Font.Normal
                }

                Text {
                    id: note
                    x: parent.width - width - 36
                    height: parent.height
                    verticalAlignment: Text.AlignVCenter
                    text: line.modelData.note ?? ""
                    textFormat: Text.PlainText
                    color: line.holds ? Theme.accent : Theme.inkSoft
                    font.family: Theme.textFont
                    font.pixelSize: Theme.smallSize
                }

                Icon {
                    x: parent.width - width - 8
                    anchors.verticalCenter: parent.verticalCenter
                    visible: line.holds
                    name: "check"
                    color: Theme.accent
                }
            }
        }
    }
}
