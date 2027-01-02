import QtQuick
import Flow

// A word among others, underlined when it is the one shown.
Pressable {
    id: tab

    property bool current: false
    property alias font: word.font
    property alias wordHeight: word.height
    // Where the line stands.
    required property real lineAt

    width: word.width
    Accessible.role: Accessible.PageTab
    Accessible.selected: tab.current

    Text {
        id: word
        height: tab.height
        verticalAlignment: Text.AlignVCenter
        text: tab.label
        textFormat: Text.PlainText
        color: tab.current || tab.hovered ? Theme.ink : Theme.inkSoft
        Accessible.ignored: true
    }

    Rectangle {
        y: tab.lineAt
        width: parent.width
        height: 3
        radius: 1.5
        visible: tab.current
        color: Theme.accent
    }

    FocusRing {
        control: tab
        anchors.leftMargin: -10
        anchors.rightMargin: -10
    }
}
