pragma ComponentBehavior: Bound

import QtQuick
import Flow

// The home page, or that of a category, as the server composes it. What is declared inside comes
// under its rows.
FocusScope {
    id: home

    signal play(string video, string title, double position)
    // The page of a title, by its identifier.
    signal open(string workId)
    // A search is wanted.
    signal searched()
    // The page is being read, the first time or again.
    signal asked()

    required property Catalogue catalogue
    property string category
    default property alias more: rows.data
    property alias view: view
    property alias last: view.last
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

    onCategoryChanged: {
        view.rewind();
        // From the first row again, once there are some.
        hero.focus = true;
        home.refresh();
    }
    // Once the rows have taken it in.
    onAnswerChanged: Qt.callLater(view.settle)
    Keys.onDownPressed: event => event.accepted = view.step(1)
    Keys.onUpPressed: event => event.accepted = view.step(-1)

    ServerPage {
        id: page
    }

    // Why the page may not be up to date, and what is missing from the library, which would be
    // looked for in vain.
    component Skipped: Message {
        readonly property var folders: home.category === "" ? Array.from(home.catalogue.skipped) : []
        readonly property string missing: folders.length > 0 ? qsTr("Dossiers illisibles ou vides (%1) : %2").arg(folders.length).arg(folders.join(", ")) : ""

        x: Theme.margin
        width: home.width - 2 * Theme.margin
        text: [home.error, missing].filter(line => line !== "").join("\n")
        color: Theme.inkSoft
        font.pixelSize: Theme.smallSize
    }

    component Started: Rail {
        id: started

        key: "video"
        pictureHeight: Theme.wideHeight
        width: parent?.width ?? 0
        onActiveFocusChanged: {
            if (started.activeFocus)
                view.arrive(started);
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

    PageView {
        id: view
        objectName: "view"
        anchors.fill: parent
        // Not `visible`, which is false under another page too.
        contentHeight: (skipped.text !== "" ? skipped.y + skipped.height : rows.y + rows.height) + Theme.margin
        visible: !home.bare
        stops: [hero].concat(Array.from(rows.children))
        crown: hero

        Hero {
            id: hero
            focus: true
            width: parent.width
            works: home.answer.featured ?? []
            onPlay: (video, title, position) => home.play(video, title, position)
            onOpen: id => home.open(id)
            onActiveFocusChanged: {
                if (hero.activeFocus)
                    view.arrive(hero);
            }
        }

        Column {
            id: rows

            // Where it stood before its last move.
            property real stood: 0

            // The hero over them came or went: what is looked at stays in sight.
            onYChanged: {
                if (view.contentY > 0 && rows.stood < view.contentY + view.height / 2)
                    view.shift(rows.y - rows.stood);
                rows.stood = rows.y;
            }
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
                        view.arrive(recent);
                }
                delegate: WorkPoster {
                    required property var modelData

                    work: modelData
                    onClicked: home.open(modelData.id)
                }
            }
        }

        Skipped {
            id: skipped
            y: rows.y + rows.height + Theme.section
            horizontalAlignment: Text.AlignLeft
        }
    }

    // With nothing else to show, under what is said of it.
    Skipped {
        anchors.top: notice.bottom
        anchors.topMargin: Theme.gutter
        horizontalAlignment: Text.AlignHCenter
        visible: notice.visible && !notice.loading && home.error === "" && text !== ""
    }

    Notice {
        id: notice

        // Some files are there, of which none is known as a film or an episode.
        readonly property bool unknown: home.category === "" && home.catalogue.videos.length > 0

        visible: home.bare
        focus: actionable
        // What is known stays said while it is asked again.
        loading: home.error === "" ? home.answer.recent === undefined : home.loading
        error: home.error
        retriable: String(home.catalogue.server) !== ""
        icon: "video_library"
        title: {
            if (home.category === "films")
                return qsTr("Aucun film pour l’instant");
            if (home.category === "series")
                return qsTr("Aucune série pour l’instant");
            if (home.category === "animes")
                return qsTr("Aucun animé pour l’instant");
            return notice.unknown ? qsTr("Aucun titre reconnu pour l’instant") : qsTr("Rien à regarder pour l’instant");
        }
        detail: {
            if (notice.unknown)
                return qsTr("Les fichiers se trouvent par la recherche, avec leur nom ou celui de leur dossier.");
            return home.category === "" ? qsTr("Dépose des fichiers dans le dossier des médias.") : qsTr("Les titres reconnus se rangent ici d’eux-mêmes.");
        }
        action: notice.unknown ? qsTr("Rechercher un fichier") : ""
        actionIcon: "search"
        onRetried: home.catalogue.reload()
        onActed: home.searched()
    }
}
