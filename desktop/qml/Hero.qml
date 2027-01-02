pragma ComponentBehavior: Bound

import QtQuick
import Flow

// The works the server features, one at a time, over the top of a page.
FocusScope {
    id: hero

    signal play(string video, string title, double position)
    signal open(string workId)

    // `featured` of the contract.
    property var works: []
    // The one shown, by name: the list may change under it. The first until one is chosen.
    property string chosen
    // The one the keyboard was last placed for.
    property string settledOn
    readonly property int index: Math.max(0, works.findIndex(work => work.id === hero.chosen))
    readonly property var work: works[index] ?? null
    readonly property bool playable: work !== null && work.resume !== null

    // Where the rows begin, over the bottom of the picture.
    readonly property real rows: height - 100

    function turn(by) {
        const next = hero.works[hero.index + by];
        if (!next)
            return;
        // The keyboard goes from dot to dot.
        const onDots = dots.activeFocus;
        hero.chosen = next.id;
        hero.settle(onDots);
    }

    // The keyboard goes to the first button, or to the dot of the work shown when asked. On the
    // details of a work that is still shown, it stays there.
    function settle(onDots) {
        const id = hero.work?.id ?? "";
        const same = id === hero.settledOn;
        hero.settledOn = id;
        if (same && details.focus)
            return;
        const to = onDots ? points.itemAt(hero.index) : hero.playable ? play : details;
        if (to)
            to.focus = true;
    }

    visible: works.length > 0
    // Once there are dots for them.
    onWorksChanged: Qt.callLater(() => hero.settle(dots.activeFocus))
    height: Math.max(660, Math.round(width * 660 / 1440))
    Keys.onLeftPressed: hero.turn(-1)
    Keys.onRightPressed: hero.turn(1)

    Backdrop {
        anchors.fill: parent
        across: 900
        rise: 300
        source: Server.image(hero.work?.backdrop ?? "")
    }

    Logo {
        x: Theme.margin
        anchors.bottom: facts.top
        anchors.bottomMargin: 24
        source: Server.image(hero.work?.logo ?? "")
        title: hero.work?.title ?? ""
    }

    Text {
        id: facts
        objectName: "facts"
        x: Theme.margin
        anchors.bottom: overview.visible ? overview.top : play.top
        anchors.bottomMargin: overview.visible ? 14 : 20
        width: 520
        height: 18
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
        text: hero.work ? Words.list([
            Words.years(hero.work),
            Words.rating(hero.work),
            !hero.work.seasons ? "" : (hero.work.seasons === 1 ? qsTr("%1 saison") : qsTr("%1 saisons")).arg(hero.work.seasons),
            hero.work.genres.join(", "),
            Words.certification(hero.work)
        ]) : ""
        textFormat: Text.PlainText
        color: Theme.inkSoft
        font.family: Theme.textFont
        font.pixelSize: Theme.smallSize
    }

    Text {
        id: overview
        x: Theme.margin
        anchors.bottom: play.top
        anchors.bottomMargin: 20
        width: 520
        visible: text !== ""
        wrapMode: Text.Wrap
        maximumLineCount: 3
        elide: Text.ElideRight
        lineHeightMode: Text.FixedHeight
        lineHeight: 23
        text: hero.work?.overview ?? ""
        textFormat: Text.PlainText
        color: Theme.ink
        font.family: Theme.textFont
        font.pixelSize: Theme.textSize
    }

    PillButton {
        id: play
        x: Theme.margin
        y: hero.height - 261
        focus: true
        visible: hero.playable
        primary: true
        icon: "play_arrow"
        text: Words.resume(hero.work?.resume)
        onClicked: hero.play(hero.work.resume.video, hero.work.title, hero.work.resume.position)
        Keys.onRightPressed: details.forceActiveFocus()
    }

    PillButton {
        id: details
        x: hero.playable ? play.x + play.width + Theme.buttonGap : Theme.margin
        y: play.y
        icon: "info_outline"
        text: qsTr("Détails")
        onClicked: hero.open(hero.work.id)
        Keys.onLeftPressed: event => {
            event.accepted = hero.playable;
            if (hero.playable)
                play.forceActiveFocus();
        }
    }

    Row {
        id: dots
        x: Theme.margin
        // The places to click are larger than the dots.
        y: hero.height - 207
        visible: hero.works.length > 1

        Repeater {
            id: points
            model: hero.works.length
            delegate: Pressable {
                id: dot

                required property int index
                readonly property bool current: index === hero.index

                objectName: "dot" + index
                width: mark.width + 8
                height: 24
                label: qsTr("%1, %2 sur %3").arg(hero.works[index]?.title ?? "").arg(index + 1).arg(hero.works.length)
                // One stop, whatever they are.
                activeFocusOnTab: current || activeFocus
                onClicked: {
                    hero.chosen = hero.works[index].id;
                    hero.settle(dots.activeFocus);
                }

                Rectangle {
                    id: mark
                    anchors.verticalCenter: parent.verticalCenter
                    width: dot.current ? 26 : 8
                    height: 8
                    radius: 4
                    color: dot.current ? Theme.accent : dot.hovered ? Theme.inkSoft : Theme.rule

                    FocusRing {
                        control: dot
                        around: 4
                    }
                }
            }
        }
    }
}
