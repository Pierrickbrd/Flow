pragma ComponentBehavior: Bound

import QtQuick

// The page of a series: the episodes of a season, or what there is to know of the whole.
WorkPage {
    id: page

    // The season shown, by number: that of the episode to go on with until another is chosen.
    property int season: -1
    property bool about: false

    readonly property var seasons: work.seasons ?? []
    readonly property var shown: seasons.find(season => season.number === page.season) ?? null

    function named(season) {
        if (season.title !== "")
            return season.title;
        return season.number === 0 ? qsTr("Épisodes spéciaux") : qsTr("Saison %1").arg(season.number);
    }

    // "22 épisodes", or the other word.
    function count(number, one, many) {
        return (number === 1 ? one : many).arg(number);
    }

    function onDisk(season) {
        return season.episodes.some(episode => episode.video !== null);
    }

    function change(number) {
        const anew = number !== page.season;
        page.season = number;
        // Copies: what is taken as it is stays a view of the answer.
        episodes.show(Array.from(page.shown?.episodes ?? [], episode => Object.assign({}, episode)), anew);
    }

    facts: there ? Words.list([Words.years(work), Words.rating(work), Words.certification(work), work.creators.length > 0 ? qsTr("Créée par %1").arg(work.creators.join(", ")) : ""]) : ""
    rows: [tabs, seasonMenu, episodes, cast]
    onRead: {
        if (page.shown)
            page.change(page.season);
        else
            page.change(page.resume?.season ?? (page.seasons.find(season => page.onDisk(season)) ?? page.seasons.find(season => season.number > 0) ?? page.seasons[0])?.number ?? -1);
    }

    component Tab: Pressable {
        id: tab

        property bool current: false

        width: word.width
        height: 37
        activeFocusOnTab: current || activeFocus
        Accessible.role: Accessible.PageTab
        Accessible.selected: tab.current

        Heading {
            id: word
            text: tab.label
            color: tab.current || tab.hovered ? Theme.ink : Theme.inkSoft
            Accessible.ignored: true
        }

        Rectangle {
            y: 34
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

    component Fact: Column {
        id: fact

        required property string name
        required property string value

        visible: value !== ""
        spacing: 2

        Text {
            height: 18
            text: fact.name
            textFormat: Text.PlainText
            color: Theme.inkSoft
            font.family: Theme.textFont
            font.pixelSize: Theme.smallSize
        }

        Text {
            width: fact.width
            wrapMode: Text.Wrap
            lineHeightMode: Text.FixedHeight
            lineHeight: 23
            text: fact.value
            textFormat: Text.PlainText
            color: Theme.ink
            font.family: Theme.textFont
            font.pixelSize: Theme.textSize
        }
    }

    Item {
        id: sections

        // Three columns in the page, as the episodes.
        readonly property real column: (width - 2 * Theme.gutter) / 3

        x: Theme.margin
        width: page.width - 2 * Theme.margin
        // The tabs and the menu do not move under the pointer when there is less to show.
        height: Math.max(page.about ? said.y + said.height : episodes.y + episodes.height, page.height - 104 - Theme.margin)

        Rectangle {
            y: 36
            width: parent.width
            height: 1
            color: Theme.rule
        }

        FocusScope {
            id: tabs
            width: parent.width
            height: 37
            onActiveFocusChanged: {
                if (tabs.activeFocus)
                    page.view.arrive(tabs);
            }

            Tab {
                id: first
                objectName: "episodes"
                focus: true
                label: qsTr("Épisodes")
                current: !page.about
                onClicked: {
                    page.about = false;
                    first.forceActiveFocus();
                }
                Keys.onRightPressed: second.press()
            }

            Tab {
                id: second
                objectName: "about"
                x: first.width + 45
                label: qsTr("À propos")
                current: page.about
                onClicked: {
                    page.about = true;
                    second.forceActiveFocus();
                }
                Keys.onLeftPressed: first.press()
            }
        }

        Choice {
            id: seasonMenu
            objectName: "season"
            y: 60
            visible: !page.about && page.shown !== null
            menuWidth: 360
            label: qsTr("Saison")
            text: page.shown ? page.named(page.shown) : ""
            lines: Array.from(page.seasons, season => ({
                        name: page.named(season),
                        value: String(season.number),
                        note: page.onDisk(season) ? page.count(season.episodes.length, qsTr("%1 épisode"), qsTr("%1 épisodes")) : season.number === 0 ? qsTr("pas téléchargés") : qsTr("pas téléchargée")
                    }))
            value: String(page.season)
            onChosen: value => page.change(Number(value))
            onActiveFocusChanged: {
                if (seasonMenu.activeFocus)
                    page.view.arrive(seasonMenu);
            }
        }

        Text {
            objectName: "count"
            x: seasonMenu.width + Theme.buttonGap
            y: seasonMenu.y
            height: seasonMenu.height
            verticalAlignment: Text.AlignVCenter
            visible: seasonMenu.visible
            text: {
                if (!page.shown)
                    return "";
                const all = page.shown.episodes;
                const seen = all.filter(episode => episode.seen).length;
                return [
                    page.count(all.length, qsTr("%1 épisode"), qsTr("%1 épisodes")),
                    seen === 0 ? "" : page.count(seen, qsTr("%1 vu"), qsTr("%1 vus")),
                    page.onDisk(page.shown) ? "" : qsTr("aucun téléchargé")
                ].filter(said => said !== "").join(" · ");
            }
            textFormat: Text.PlainText
            color: Theme.inkSoft
            font.family: Theme.textFont
            font.pixelSize: Theme.smallSize
        }

        CardGrid {
            id: episodes
            name: "episodesGrid"
            y: 124
            width: parent.width
            visible: !page.about && cards.length > 0
            view: page.view
            start: page.rowsAt + y
            columns: 3
            // A picture, its title, its date and two lines.
            lineHeight: Math.round(cardWidth * 9 / 16) + Theme.pictureGap + 20 + Theme.lineGap + 18 + Theme.lineGap + 36
            key: "number"
            onOutAbove: page.view.step(-1)
            delegate: WideCard {
                id: card

                required property int index
                readonly property var episode: episodes.cards[index] ?? null
                readonly property var kept: episode?.progress ?? null

                width: episodes.cardWidth
                title: {
                    if (!card.episode)
                        return "";
                    return card.episode.title === "" ? qsTr("Épisode %1").arg(card.episode.number) : card.episode.number + ". " + card.episode.title;
                }
                subtitle: Words.date(card.episode?.airDate)
                summary: card.episode?.overview ?? ""
                image: Server.image(card.episode?.still ?? "")
                absent: !card.episode?.video
                seen: !card.absent && (card.episode?.seen ?? false)
                mention: {
                    if (card.absent)
                        return qsTr("Pas téléchargé");
                    if (card.seen)
                        return qsTr("Vu");
                    return Words.length(card.kept ? card.kept.duration - card.kept.position : (card.episode?.runtime ?? 0) * 60);
                }
                progress: card.kept && !card.absent ? card.kept.position / card.kept.duration : 0
                onClicked: page.play(card.episode.video, page.work.title, card.kept?.position ?? 0)
            }
        }

        Item {
            id: said
            objectName: "said"
            y: 72
            width: parent.width
            height: cast.y + cast.height
            visible: page.about

            Heading {
                visible: whole.visible
                text: qsTr("Résumé")
            }

            Text {
                id: whole
                y: 40
                width: sections.column * 2 - Theme.gutter
                visible: text !== ""
                wrapMode: Text.Wrap
                lineHeightMode: Text.FixedHeight
                lineHeight: 23
                text: page.work.overview ?? ""
                textFormat: Text.PlainText
                color: Theme.inkSoft
                font.family: Theme.textFont
                font.pixelSize: Theme.textSize
            }

            Grid {
                id: known
                x: 2 * (sections.column + Theme.gutter)
                y: 4
                columns: 2
                columnSpacing: Theme.gutter
                rowSpacing: 15

                Fact {
                    width: (sections.column - Theme.gutter) / 2
                    name: qsTr("Création")
                    value: page.work.creators?.join(", ") ?? ""
                }

                Fact {
                    width: (sections.column - Theme.gutter) / 2
                    name: qsTr("Années")
                    value: page.there ? Words.years(page.work) : ""
                }

                Fact {
                    width: (sections.column - Theme.gutter) / 2
                    name: qsTr("Genres")
                    value: page.work.genres?.join(", ") ?? ""
                }
            }

            CastRail {
                id: cast
                objectName: "cast"
                x: -Theme.margin
                y: Math.max(whole.text === "" ? 0 : whole.y + whole.height, known.y + known.height) + Theme.section
                width: page.width
                model: page.work.cast ?? []
                onActiveFocusChanged: {
                    if (cast.activeFocus)
                        page.view.arrive(cast);
                }
            }
        }
    }
}
