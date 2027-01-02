pragma ComponentBehavior: Bound

import QtQuick

// What the library has for the words written in the header: its works, then the files that belong
// to none, which are played from here.
FocusScope {
    id: page

    signal play(string video, string title, double position)
    signal open(string workId)

    required property Catalogue catalogue
    // As it is being written.
    required property string text
    property alias last: view.last

    readonly property string wanted: text.trim()
    // What the server was last asked, and what the cards shown were found for.
    property string asked
    property string answered
    readonly property bool failed: !results.loading && results.error !== "" && answered !== asked
    readonly property bool found: works.cards.length + files.cards.length > 0 && !failed
    // Whether there is something here for the keyboard.
    readonly property bool enterable: found || again.visible

    function refresh() {
        pause.stop();
        page.asked = page.wanted;
        if (page.wanted !== "") {
            results.works({ q: page.wanted });
        } else {
            page.answered = "";
            results.clear();
        }
    }

    // Nothing is left of a search that was erased; another one waits for the end of the word.
    onWantedChanged: {
        if (page.wanted === "")
            page.refresh();
        else
            pause.restart();
    }
    Keys.onDownPressed: event => event.accepted = view.step(1)
    Keys.onUpPressed: event => event.accepted = view.step(-1)

    Timer {
        id: pause
        interval: 250
        onTriggered: page.refresh()
    }

    ServerPage {
        id: results
        // Copies: what is taken as it is stays a view of the answer.
        onAnswerChanged: {
            const anew = page.answered !== page.asked;
            works.show(Array.from(results.answer.works ?? [], work => Object.assign({}, work)), anew);
            files.show(Array.from(results.answer.files ?? [], file => Object.assign({}, file)), anew);
            if (anew) {
                view.rewind();
                (works.cards.length > 0 ? works : files).focus = true;
            }
            // Once the grids have taken it in.
            Qt.callLater(view.settle);
        }
        onLoadingChanged: {
            if (!results.loading && results.error === "")
                page.answered = page.asked;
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
            }
        }
    }

    Column {
        id: words

        readonly property bool none: !page.failed && page.answered !== ""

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
            text: qsTr("Aucun titre pour « %1 »").arg(page.answered)
            font.pixelSize: Theme.brandSize
        }

        Message {
            width: parent.width
            text: {
                if (page.failed)
                    return results.error;
                if (words.none)
                    return qsTr("Vérifie l’orthographe, ou essaie le titre original.");
                return page.wanted === "" ? qsTr("Cherche un titre, ou le nom d’un fichier ou d’un dossier.") : qsTr("Chargement…");
            }
        }

        PillButton {
            id: again
            anchors.horizontalCenter: parent.horizontalCenter
            focus: visible
            // An address that is refused stays so until the application is started again.
            visible: page.failed && String(page.catalogue.server) !== ""
            text: qsTr("Réessayer")
            onClicked: page.refresh()
        }
    }
}
