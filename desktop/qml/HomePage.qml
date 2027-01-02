pragma ComponentBehavior: Bound

import QtQuick

// The home page, or that of a category, as the server composes it. What is declared inside comes
// under its rows.
FocusScope {
    id: home

    signal play(string video, string title, double position)
    // The page of a title, by its identifier.
    signal open(string workId)
    // The page is being read, the first time or again.
    signal asked()

    required property Catalogue catalogue
    property string category
    default property alias more: rows.data
    property alias view: view
    // Nothing of the page stands under the header yet.
    readonly property bool atTop: hero.visible && view.contentY < 200

    readonly property var answer: page.answer
    readonly property bool bare: ["featured", "resume", "next", "recent"].every(row => !(home.answer[row]?.length > 0))
    readonly property bool loading: catalogue.loading || page.loading
    readonly property string error: page.error || catalogue.error

    function refresh() {
        page.home(home.category);
        home.asked();
    }

    // The row the keyboard was on last: it may come back to it, from the player or another
    // window, without the page moving. None to have it shown again.
    property Item last

    // The rows, in their order, and whether the keyboard has something to do there.
    function stops() {
        return [hero].concat(Array.from(rows.children)).map(row => ({ row: row, open: row === hero ? hero.canStop : row.visible }));
    }

    // To the row above or below; false when there is none.
    function step(by) {
        const open = home.stops().filter(stop => stop.open);
        const at = open.findIndex(stop => stop.row.activeFocus);
        const to = at < 0 && by < 0 ? undefined : open[at + by]?.row;
        to?.forceActiveFocus();
        return to !== undefined;
    }

    // The row that had the keyboard may be gone: the next one takes it, or else the last.
    function settle() {
        const all = home.stops();
        const at = all.findIndex(stop => stop.row.focus);
        if (all[at]?.open)
            return;
        const open = all.filter(stop => stop.open);
        const to = all.slice(at + 1).find(stop => stop.open) ?? open[open.length - 1];
        if (!to)
            return;
        // Nobody asked to go there: the page does not move.
        home.last = to.row;
        to.row.focus = true;
    }

    // The keyboard is on this row, and on this part of it.
    function arrive(row, part = row) {
        if (row === home.last)
            return;
        home.last = row;
        home.reveal(part);
    }

    // Moves the page at once.
    function shift(by) {
        glide.stop();
        view.contentY += by;
    }

    // Brings a part of the page between the header and the bottom of the window.
    function reveal(part) {
        const y = part.mapToItem(view.contentItem, 0, 0).y;
        const top = part === hero ? 0 : y - 104;
        const bottom = part === hero ? 0 : y + part.height + Theme.gutter - view.height;
        const place = Math.min(Math.max(view.contentY, bottom), top);
        glide.stop();
        glide.to = Math.max(0, Math.min(place, view.contentHeight - view.height));
        glide.start();
    }

    onCategoryChanged: {
        glide.stop();
        view.contentY = 0;
        home.last = null;
        // From the first row again, once there are some.
        hero.focus = true;
        home.refresh();
    }
    // Once the rows have taken it in.
    onAnswerChanged: Qt.callLater(home.settle)
    Keys.onDownPressed: event => event.accepted = home.step(1)
    Keys.onUpPressed: event => event.accepted = home.step(-1)

    ServerPage {
        id: page
    }

    component Started: Rail {
        id: started

        key: "video"
        pictureHeight: Theme.wideHeight
        width: parent?.width ?? 0
        onActiveFocusChanged: {
            if (started.activeFocus)
                home.arrive(started);
        }
        delegate: WideCard {
            required property var modelData

            title: modelData.title
            subtitle: {
                const number = Words.number(modelData.season, modelData.episode);
                if (number === "")
                    return String(modelData.year ?? modelData.folder ?? "");
                return modelData.episodeTitle ? number + " — " + modelData.episodeTitle : number;
            }
            image: Server.image(modelData.image ?? "")
            mention: Words.length(modelData.duration - modelData.position)
            progress: modelData.duration > 0 ? modelData.position / modelData.duration : 0
            onClicked: home.play(modelData.video, modelData.title, modelData.position)
        }
    }

    Flickable {
        id: view
        objectName: "view"
        anchors.fill: parent
        contentHeight: rows.y + rows.height + Theme.margin
        boundsBehavior: Flickable.StopAtBounds
        visible: !home.bare
        onMovementStarted: glide.stop()

        NumberAnimation {
            id: glide
            target: view
            property: "contentY"
            duration: 200
            easing.type: Easing.OutCubic
        }

        Hero {
            id: hero
            focus: true
            width: parent.width
            works: home.answer.featured ?? []
            onPlay: (video, title, position) => home.play(video, title, position)
            onActiveFocusChanged: {
                if (hero.activeFocus)
                    home.arrive(hero);
            }
        }

        Column {
            id: rows
            y: hero.works.length > 0 ? hero.rows : 104
            width: parent.width
            spacing: Theme.section

            Started {
                id: resume
                objectName: "resume"
                title: qsTr("Reprendre la lecture")
                model: home.answer.resume ?? []
            }

            Started {
                id: next
                objectName: "next"
                title: qsTr("À suivre")
                model: home.answer.next ?? []
            }

            Rail {
                id: recent
                objectName: "recent"
                width: parent.width
                title: qsTr("Ajouts récents")
                pictureHeight: Theme.posterHeight
                model: home.answer.recent ?? []
                onActiveFocusChanged: {
                    if (recent.activeFocus)
                        home.arrive(recent);
                }
                delegate: WorkPoster {
                    required property var modelData

                    work: modelData
                    onClicked: home.open(modelData.id)
                }
            }
        }
    }

    Column {
        anchors.centerIn: parent
        width: parent.width - 2 * Theme.margin
        spacing: Theme.buttonGap
        visible: home.bare

        Message {
            width: parent.width
            text: {
                if (home.loading)
                    return qsTr("Chargement…");
                if (home.error !== "")
                    return home.error;
                if (home.answer.recent === undefined)
                    return qsTr("Chargement…");
                if (home.category === "films")
                    return qsTr("Aucun film dans la bibliothèque");
                if (home.category === "series")
                    return qsTr("Aucune série dans la bibliothèque");
                if (home.category === "animes")
                    return qsTr("Aucun animé dans la bibliothèque");
                if (home.catalogue.videos.length > 0)
                    return qsTr("Aucun titre reconnu pour l’instant : les fichiers sont dans « Toutes les vidéos »");
                return qsTr("Aucune vidéo dans la bibliothèque");
            }
        }

        PillButton {
            anchors.horizontalCenter: parent.horizontalCenter
            focus: visible
            // An address that is refused stays so until the application is started again.
            visible: !home.loading && home.error !== "" && String(home.catalogue.server) !== ""
            text: qsTr("Réessayer")
            onClicked: home.catalogue.reload()
        }
    }
}
