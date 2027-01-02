pragma ComponentBehavior: Bound

import QtQuick
import Flow

// Over the page: which title a file really is, among those TMDB finds.
FocusScope {
    id: dialog

    signal closed()

    required property Correction correction
    required property string video
    // The name of the file, without its extension; empty when it is not known.
    required property string file
    // A film takes a film, an episode a series: movie or tv.
    required property string type
    // What is sought first.
    required property string title
    // Why the last correction was not kept.
    property string failure

    readonly property bool found: results.count > 0 && !search.failed
    // Not what was found for other words than those written now.
    readonly property bool valid: found && search.answered === search.wanted && !correction.sending

    function step(by) {
        const open = [box, results, again, buttons].filter(stop => stop.visible);
        open[open.findIndex(stop => stop.activeFocus) + by]?.forceActiveFocus();
    }

    // What is on its way ends first: it says how here.
    function close() {
        if (!dialog.correction.sending)
            dialog.closed();
    }

    Accessible.role: Accessible.Dialog
    Accessible.name: heading.text
    Component.onCompleted: {
        box.text = dialog.title;
        search.refresh();
    }
    Keys.onEscapePressed: event => {
        if (!event.isAutoRepeat)
            dialog.close();
    }
    Keys.onDownPressed: dialog.step(1)
    Keys.onUpPressed: dialog.step(-1)

    Connections {
        target: dialog.correction
        function onFailed(error) {
            dialog.failure = error;
        }
    }

    Search {
        id: search
        words: box.text
        // TMDB is asked each time, two at once at most.
        rest: 500
        onSought: words => search.search(dialog.type, words)
        onReady: {
            if (box.activeFocus && dialog.found)
                results.forceActiveFocus();
        }
        // Copies: what is taken as it is stays a view of the answer.
        onAnswerChanged: results.model = Array.from(search.answer.results ?? [], work => Object.assign({}, work))
    }

    // Nothing under it is for the pointer.
    Rectangle {
        anchors.fill: parent
        color: Qt.alpha(Theme.paper, 0.72)

        MouseArea {
            anchors.fill: parent
            hoverEnabled: true
            onWheel: wheel => wheel.accepted = true
        }
    }

    Rectangle {
        id: sheet
        anchors.centerIn: parent
        width: 640
        height: Math.min(560, parent.height - 2 * Theme.gutter)
        radius: 16
        color: Theme.surface

        Heading {
            id: heading
            x: 32
            y: 28
            width: parent.width - 2 * x - Theme.buttonSize
            height: 34
            text: qsTr("Quel est ce titre ?")
            font.pixelSize: Theme.brandSize
        }

        Text {
            x: 32
            y: 76
            width: parent.width - 2 * x
            height: 16
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideMiddle
            text: {
                // What is corrected is the name the episodes were recognised under.
                if (dialog.type === "tv")
                    return dialog.file === "" ? qsTr("Ce fichier et ceux du même nom de série") : qsTr("Ce fichier et ceux du même nom de série : %1").arg(dialog.file);
                return dialog.file === "" ? "" : qsTr("Fichier : %1").arg(dialog.file);
            }
            textFormat: Text.PlainText
            maximumLineCount: 1
            color: Theme.inkSoft
            font.family: Theme.textFont
            font.pixelSize: Theme.smallSize
        }

        SearchBox {
            id: box
            focus: true
            name: "sought"
            x: 32
            y: 108
            width: parent.width - 2 * x
            radius: 10
            color: Theme.raised
            enabled: !dialog.correction.sending
            label: qsTr("Titre à chercher")
            hint: qsTr("Titre")
            onEntered: search.enter()
        }

        ListView {
            id: results
            objectName: "candidates"
            x: 24
            y: 168
            width: parent.width - 2 * x
            height: buttons.y - y - Theme.buttonGap
            visible: dialog.found
            enabled: !dialog.correction.sending
            clip: true
            spacing: 8
            boundsBehavior: Flickable.StopAtBounds
            highlightMoveDuration: 0
            activeFocusOnTab: true
            Accessible.role: Accessible.List
            Accessible.name: qsTr("Titres trouvés")

            delegate: Pressable {
                id: row

                required property int index
                required property var modelData
                readonly property bool current: ListView.isCurrentItem

                width: ListView.view.width
                height: 92
                label: modelData.title
                // The list is one stop, and its arrows go from title to title.
                activeFocusOnTab: false
                Accessible.role: Accessible.ListItem
                Accessible.description: about.text
                Accessible.selectable: true
                Accessible.selected: row.current
                // Chosen, and nothing said to the server yet.
                onClicked: {
                    results.currentIndex = row.index;
                    validate.forceActiveFocus();
                }

                Rectangle {
                    anchors.fill: parent
                    radius: Theme.radius
                    visible: row.current || row.hovered
                    color: row.current ? Theme.wash : Theme.raised
                    border.color: Theme.accent
                    border.width: row.activeFocus ? 2 : 0
                }

                Picture {
                    x: 12
                    y: 4
                    width: 56
                    height: 84
                    radius: 6
                    cache: false
                    source: Server.image(row.modelData.poster ?? "")
                }

                Text {
                    x: 88
                    y: 23
                    width: parent.width - x - 56
                    height: 20
                    verticalAlignment: Text.AlignVCenter
                    elide: Text.ElideRight
                    text: row.label
                    textFormat: Text.PlainText
                    maximumLineCount: 1
                    color: Theme.ink
                    font.family: Theme.textFont
                    font.pixelSize: Theme.textSize
                    font.weight: Font.DemiBold
                }

                Text {
                    id: about
                    x: 88
                    y: 49
                    width: parent.width - x - 56
                    height: 18
                    verticalAlignment: Text.AlignVCenter
                    elide: Text.ElideRight
                    text: [dialog.type === "tv" ? qsTr("Série") : qsTr("Film"), row.modelData.year ?? "", row.modelData.originalTitle === row.label ? "" : row.modelData.originalTitle].filter(word => word).join(" · ")
                    textFormat: Text.PlainText
                    maximumLineCount: 1
                    color: Theme.inkSoft
                    font.family: Theme.textFont
                    font.pixelSize: Theme.smallSize
                }

                Icon {
                    x: parent.width - width - 20
                    anchors.verticalCenter: parent.verticalCenter
                    visible: row.current
                    name: "check"
                    color: Theme.accent
                }
            }
        }

        Message {
            x: 32
            y: results.y
            width: parent.width - 2 * x
            height: results.height
            verticalAlignment: Text.AlignVCenter
            visible: !dialog.found
            text: {
                if (search.loading)
                    return qsTr("Chargement…");
                if (search.failed)
                    return search.error;
                return search.answered === "" ? qsTr("Cherche le titre de ce fichier.") : qsTr("Aucun titre pour « %1 »").arg(search.answered);
            }
        }

        PillButton {
            id: again
            anchors.horizontalCenter: parent.horizontalCenter
            y: results.y + results.height / 2 + Theme.gutter
            visible: search.failed && !search.loading
            text: qsTr("Réessayer")
            onClicked: {
                box.forceActiveFocus();
                search.enter();
            }
        }

        Text {
            objectName: "outcome"
            x: 32
            width: buttons.x - x - Theme.buttonGap
            anchors.verticalCenter: buttons.verticalCenter
            wrapMode: Text.Wrap
            maximumLineCount: 4
            elide: Text.ElideRight
            text: dialog.correction.sending ? qsTr("Enregistrement…") : dialog.failure
            textFormat: Text.PlainText
            color: Theme.ink
            font.family: Theme.textFont
            font.pixelSize: Theme.smallSize
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        FocusScope {
            id: buttons
            x: parent.width - width - 32
            y: parent.height - height - Theme.gutter
            width: validate.x + validate.width
            height: Theme.buttonSize

            PillButton {
                id: cancel
                text: qsTr("Annuler")
                pressable: !dialog.correction.sending
                onClicked: dialog.close()
                Keys.onRightPressed: validate.forceActiveFocus()
            }

            PillButton {
                id: validate
                x: cancel.width + Theme.buttonGap
                focus: true
                text: qsTr("Valider")
                primary: true
                pressable: dialog.valid
                onClicked: {
                    dialog.failure = "";
                    dialog.correction.send(dialog.video, results.model[results.currentIndex].work);
                }
                Keys.onLeftPressed: cancel.forceActiveFocus()
            }
        }

        Cross {
            objectName: "shut"
            x: parent.width - width - 12
            y: 10
            label: qsTr("Fermer")
            pressable: !dialog.correction.sending
            onClicked: dialog.close()
        }
    }
}
