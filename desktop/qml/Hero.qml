pragma ComponentBehavior: Bound

import QtQuick

// The works the server features, one at a time, over the top of a page.
FocusScope {
    id: hero

    signal play(string video, string title, double position)

    // `featured` of the contract.
    property var works: []
    // The one shown, by name: the list may change under it. The first until one is chosen.
    property string chosen
    readonly property int index: Math.max(0, works.findIndex(work => work.id === hero.chosen))
    readonly property var work: works[index] ?? null
    readonly property bool playable: work !== null && work.resume !== null
    // Whether the keyboard has something to do here.
    readonly property bool canStop: playable || works.length > 1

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

    // The keyboard goes to the button, or to the dot of the work shown: when asked, or when
    // there is no button.
    function settle(onDots) {
        const to = onDots || !hero.playable ? points.itemAt(hero.index) : play;
        if (to)
            to.focus = true;
    }

    function facts(work) {
        const years = work.endYear && work.endYear !== work.year ? work.year + " – " + work.endYear : work.year;
        const certification = work.certification ?? "";
        return [
            years,
            work.rating === null ? "" : "★ " + work.rating.toFixed(1).replace(".", ","),
            !work.seasons ? "" : (work.seasons === 1 ? qsTr("%1 saison") : qsTr("%1 saisons")).arg(work.seasons),
            work.genres.join(", "),
            /^\d+$/.test(certification) ? certification + "+" : certification
        ].filter(fact => fact).join("   ·   ");
    }

    visible: works.length > 0
    // Once there are dots for them.
    onWorksChanged: Qt.callLater(() => hero.settle(dots.activeFocus))
    height: Math.max(660, Math.round(width * 660 / 1440))
    Keys.onLeftPressed: hero.turn(-1)
    Keys.onRightPressed: hero.turn(1)

    Picture {
        anchors.fill: parent
        radius: 0
        source: Server.image(hero.work?.backdrop ?? "")
    }

    component Veil: Rectangle {
        id: veil

        property bool across: false
        property real first: 0
        property real last: 0

        gradient: Gradient {
            orientation: veil.across ? Gradient.Horizontal : Gradient.Vertical
            GradientStop {
                position: 0
                color: Qt.alpha(Theme.paper, veil.first)
            }
            GradientStop {
                position: 1
                color: Qt.alpha(Theme.paper, veil.last)
            }
        }
    }

    Veil {
        width: parent.width * 900 / 1440
        height: parent.height
        across: true
        first: 0.94
    }

    Veil {
        anchors.bottom: parent.bottom
        width: parent.width
        height: 300
        last: 1
    }

    Veil {
        width: parent.width
        height: 110
        first: 0.8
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
        text: hero.work ? hero.facts(hero.work) : ""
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
        text: {
            const resume = hero.work?.resume;
            if (!resume)
                return "";
            return [resume.position > 0 ? qsTr("Reprendre") : qsTr("Lecture"),
                Words.number(resume.season, resume.episode)].filter(word => word !== "").join(" ");
        }
        onClicked: hero.play(hero.work.resume.video, hero.work.title, hero.work.resume.position)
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
