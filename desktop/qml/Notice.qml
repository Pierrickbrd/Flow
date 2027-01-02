import QtQuick
import Flow

// In the place of what a page shows: that it is on its way, why it did not come, or that there is
// nothing, in the words the page gives. One thing at a time, with what can be done about it.
FocusScope {
    id: notice

    // To ask the server again, or to do what `action` says.
    signal retried()
    signal acted()

    property bool loading: false
    property string error
    // An address that is refused stays so until the application is started again.
    property bool retriable: true
    // Of a page with nothing to show; the button is there for an action only.
    property string icon
    property string title
    property string detail
    property string action
    property string actionIcon

    readonly property var said: {
        if (notice.loading)
            return { detail: qsTr("Chargement…") };
        if (notice.error === "")
            return notice;
        const retry = notice.retriable ? qsTr("Réessayer") : "";
        if (notice.error === Server.unreachable())
            return {
                icon: "cloud_off",
                title: qsTr("Le serveur ne répond pas"),
                detail: qsTr("Vérifie que le serveur est allumé et sur le même réseau."),
                action: retry,
                actionIcon: "refresh"
            };
        return {
            icon: "error_outline",
            title: qsTr("Impossible d’afficher cette page"),
            detail: notice.error,
            action: retry,
            actionIcon: "refresh"
        };
    }
    // Whether there is a button, for the keyboard.
    readonly property bool actionable: button.visible

    // Of a whole page, a little over its middle.
    x: Theme.margin
    y: Math.round(parent.height / 2) - 165
    width: parent.width - 2 * Theme.margin
    implicitHeight: lines.height

    Column {
        id: lines
        width: parent.width
        spacing: 14

        // The drawing and the button stand a little further than the lines of text do.
        Item {
            width: parent.width
            height: 54
            visible: drawing.name !== ""

            Icon {
                id: drawing
                anchors.horizontalCenter: parent.horizontalCenter
                name: notice.said.icon ?? ""
                size: 48
                color: Theme.inkSoft
            }
        }

        Heading {
            width: parent.width
            height: 36
            horizontalAlignment: Text.AlignHCenter
            visible: text !== ""
            text: notice.said.title ?? ""
            font.pixelSize: Theme.brandSize
        }

        Message {
            width: parent.width
            text: notice.said.detail ?? ""
            color: Theme.inkSoft
            font.pixelSize: Theme.textSize
        }

        Item {
            width: parent.width
            height: 60
            visible: button.text !== ""

            PillButton {
                id: button
                anchors.horizontalCenter: parent.horizontalCenter
                y: 16
                focus: true
                primary: true
                icon: notice.said.actionIcon ?? ""
                text: notice.said.action ?? ""
                onClicked: {
                    if (notice.error === "")
                        notice.acted();
                    else
                        notice.retried();
                }
            }
        }
    }
}
