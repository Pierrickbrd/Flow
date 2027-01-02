pragma ComponentBehavior: Bound

import QtQuick

// The page of a work, as `/works/{id}` gives it: its picture, its title, what there is to know
// of it and the button that plays it. What is declared inside comes under.
FocusScope {
    id: page

    signal play(string video, string title, double position)
    // This video is of another work than the one of this page: `type` is movie or tv.
    signal correct(string video, string type, string title)

    required property string workId
    // What is said between the title and the button.
    property string facts
    // Where the words begin, from the left, and the facts from the bottom of the picture.
    property int side: Theme.margin
    property int lift: 198
    // Of the picture, in a window of 1440 or less.
    property int band: 480
    property alias across: backdrop.across
    property alias rise: backdrop.rise
    property int overviewLines: 3
    // What is under the button, the keyboard's way through it, and where it begins.
    default property alias more: below.data
    property var rows: []
    property real rowsAt: pictured - 4
    property alias view: view
    property alias last: view.last

    readonly property var work: server.answer
    readonly property bool there: work.id !== undefined
    readonly property bool atTop: there && view.contentY < 200
    readonly property var resume: work.resume ?? null
    // Of a film left part way.
    readonly property var progress: resume === null ? null : work.progress ?? null
    readonly property real pictured: Math.max(band, Math.round(width * band / 1440))
    // The bottom of the words.
    readonly property real wordsEnd: overview.y + (overview.text === "" ? 0 : overview.height)
    // Once the page has taken the answer in.
    signal read()

    function refresh() {
        server.work(page.workId);
    }

    Component.onCompleted: page.refresh()
    onWorkChanged: Qt.callLater(() => {
        page.read();
        view.settle();
    })
    Keys.onDownPressed: event => event.accepted = view.step(1)
    Keys.onUpPressed: event => event.accepted = view.step(-1)

    ServerPage {
        id: server
    }

    PageView {
        id: view
        objectName: "work"
        anchors.fill: parent
        contentHeight: below.y + below.height + Theme.margin
        visible: page.there
        stops: [buttons].concat(page.rows)
        crown: buttons

        Backdrop {
            id: backdrop
            width: parent.width
            height: page.pictured
            across: 800
            rise: 320
            source: Server.image(page.work.backdrop ?? "")
        }

        Logo {
            x: page.side
            anchors.bottom: facts.top
            anchors.bottomMargin: 24
            width: Math.min(implicitWidth, page.width - x - Theme.margin)
            source: Server.image(page.work.logo ?? "")
            title: page.work.title ?? ""
        }

        Text {
            id: facts
            objectName: "facts"
            x: page.side
            y: page.pictured - page.lift
            width: overview.width
            height: 18
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
            text: page.facts
            textFormat: Text.PlainText
            color: Theme.inkSoft
            font.family: Theme.textFont
            font.pixelSize: Theme.smallSize
        }

        FocusScope {
            id: buttons
            x: page.side
            y: facts.y + 36
            width: correct.x + correct.width
            height: Theme.buttonSize
            visible: page.resume !== null
            onActiveFocusChanged: {
                if (buttons.activeFocus)
                    view.arrive(buttons);
            }

            PillButton {
                id: play
                objectName: "resume"
                focus: true
                primary: true
                icon: "play_arrow"
                text: Words.resume(page.resume)
                onClicked: page.play(page.resume.video, page.work.title, page.resume.position)
                Keys.onRightPressed: correct.forceActiveFocus()
            }

            IconButton {
                id: correct
                objectName: "correct"
                x: play.width + Theme.buttonGap
                icon: "edit"
                name: qsTr("Corriger le titre")
                onClicked: page.correct(page.resume.video, page.workId.split("-")[0], page.work.title)
                Keys.onLeftPressed: play.forceActiveFocus()
            }
        }

        // How far a film was seen, and how long is left.
        ProgressLine {
            id: line
            objectName: "progress"
            x: buttons.x + buttons.width + Theme.gutter
            y: buttons.y + 20
            width: 200
            visible: page.progress !== null
            value: page.progress ? page.progress.position / page.progress.duration : 0
        }

        Text {
            x: line.x + line.width + 14
            y: buttons.y
            height: buttons.height
            verticalAlignment: Text.AlignVCenter
            visible: line.visible
            text: page.progress ? Words.length(page.progress.duration - page.progress.position) : ""
            textFormat: Text.PlainText
            color: Theme.inkSoft
            font.family: Theme.textFont
            font.pixelSize: Theme.smallSize
        }

        Text {
            id: overview
            x: page.side
            y: page.resume === null ? buttons.y : buttons.y + buttons.height + 26
            width: Math.min(640, page.width - x - Theme.margin)
            wrapMode: Text.Wrap
            maximumLineCount: page.overviewLines
            elide: Text.ElideRight
            lineHeightMode: Text.FixedHeight
            lineHeight: 23
            text: page.work.overview ?? ""
            textFormat: Text.PlainText
            color: Theme.ink
            font.family: Theme.textFont
            font.pixelSize: Theme.textSize
        }

        Item {
            id: below
            y: page.rowsAt
            width: parent.width
            height: childrenRect.height
        }
    }

    Column {
        anchors.centerIn: parent
        width: parent.width - 2 * Theme.margin
        spacing: Theme.buttonGap
        visible: !page.there

        Message {
            width: parent.width
            text: server.loading || server.error === "" ? qsTr("Chargement…") : server.error
        }

        PillButton {
            anchors.horizontalCenter: parent.horizontalCenter
            focus: visible
            visible: !server.loading && server.error !== ""
            text: qsTr("Réessayer")
            onClicked: page.refresh()
        }
    }
}
