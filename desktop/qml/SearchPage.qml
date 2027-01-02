pragma ComponentBehavior: Bound

import QtQuick

// What the library has for the words written in the header: its works, then the files that belong
// to none, which are played from here.
FocusScope {
    id: page

    signal play(string video, string title, double position)
    signal open(string workId)
    // To say which work this file is: `type` is movie or tv.
    signal correct(string video, string type, string title)
    // What was entered is there for the keyboard.
    signal ready()

    required property Catalogue catalogue
    // As it is being written.
    required property string text
    property alias last: view.last

    readonly property bool found: works.cards.length + files.cards.length > 0 && !results.failed
    // Whether there is something here for the keyboard.
    readonly property bool enterable: found || again.visible

    function refresh() {
        results.refresh();
    }

    function enter() {
        results.enter();
    }

    Keys.onDownPressed: event => event.accepted = view.step(1)
    Keys.onUpPressed: event => event.accepted = view.step(-1)

    Search {
        id: results
        words: page.text
        onSought: words => results.works({ q: words })
        onReady: page.ready()
        // Copies: what is taken as it is stays a view of the answer.
        onAnswerChanged: {
            const anew = results.answered !== results.asked;
            works.show(Array.from(results.answer.works ?? [], work => Object.assign({}, work)), anew);
            files.show(Array.from(results.answer.files ?? [], file => Object.assign({}, file)), anew);
            if (anew) {
                view.rewind();
                (works.cards.length > 0 ? works : files).focus = true;
            }
            // Once the grids have taken it in.
            Qt.callLater(view.settle);
        }
    }

    PageView {
        id: view
        objectName: "results"
        anchors.fill: parent
        // Not `visible`, which is false under the player too.
        contentHeight: (files.cards.length > 0 ? files.y + files.height : works.y + works.height) + Theme.margin
        visible: page.found
        stops: [works, files]

        Heading {
            x: Theme.margin
            y: 104
            visible: works.visible
            text: qsTr("Dans ta bibliothèque")
        }

        PosterGrid {
            id: works
            name: "worksFound"
            mixed: true
            x: Theme.margin
            y: 146
            width: parent.width - 2 * Theme.margin
            height: implicitHeight
            visible: cards.length > 0
            view: view
            start: y
            onOpen: id => page.open(id)
        }

        Heading {
            id: alone
            x: Theme.margin
            y: works.cards.length > 0 ? works.y + works.height + Theme.section : 104
            visible: files.visible
            text: qsTr("Fichiers non reconnus")
        }

        CardGrid {
            id: files
            name: "filesFound"
            x: Theme.margin
            y: alone.y + 42
            width: parent.width - 2 * Theme.margin
            height: implicitHeight
            visible: cards.length > 0
            view: view
            start: y
            columns: Math.max(1, Math.floor((width + Theme.gutter) / (Theme.wideWidth + Theme.gutter)))
            lineHeight: Math.round(cardWidth * 9 / 16) + Theme.pictureGap + 20 + Theme.lineGap + 18
            key: "video"
            delegate: WideCard {
                id: card

                required property int index
                readonly property var file: files.cards[index] ?? null
                readonly property var kept: page.catalogue.progress[file?.video ?? ""] ?? null

                width: files.cardWidth
                title: file?.title ?? ""
                subtitle: file?.folder ?? ""
                mention: kept ? Words.length(kept.duration - kept.position) : ""
                progress: kept ? kept.position / kept.duration : 0
                onClicked: page.play(card.file.video, card.file.title, card.kept?.position ?? 0)

                // Reached by Tab from its card.
                IconButton {
                    objectName: "correct"
                    x: parent.width - width - 8
                    y: 8
                    visible: (card.file?.recognised ?? null) !== null
                    activeFocusOnTab: card.GridView.isCurrentItem
                    icon: "edit"
                    name: qsTr("Corriger le titre")
                    onClicked: page.correct(card.file.video, card.file.recognised.type, card.file.recognised.title)
                }
            }
        }
    }

    Column {
        id: words

        readonly property bool none: !results.failed && results.answered !== ""

        anchors.centerIn: parent
        width: parent.width - 2 * Theme.margin
        spacing: Theme.pictureGap
        visible: !page.found

        Icon {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: words.none
            name: "search_off"
            size: 48
            color: Theme.inkSoft
        }

        Heading {
            width: parent.width
            height: 36
            horizontalAlignment: Text.AlignHCenter
            visible: words.none
            text: qsTr("Aucun titre pour « %1 »").arg(results.answered)
            font.pixelSize: Theme.brandSize
        }

        Message {
            width: parent.width
            text: {
                if (results.failed && !results.loading)
                    return results.error;
                if (words.none)
                    return qsTr("Vérifie l’orthographe, ou essaie le titre original.");
                return results.wanted === "" ? qsTr("Cherche un titre, ou le nom d’un fichier ou d’un dossier.") : qsTr("Chargement…");
            }
        }

        PillButton {
            id: again
            anchors.horizontalCenter: parent.horizontalCenter
            focus: visible
            // An address that is refused stays so until the application is started again.
            visible: results.failed && !results.loading && String(page.catalogue.server) !== ""
            text: qsTr("Réessayer")
            onClicked: page.refresh()
        }
    }
}
