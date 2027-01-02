pragma ComponentBehavior: Bound

import QtQuick

// The page of a tab: the rows of the home page and, for a category, all of its works under them.
HomePage {
    id: page

    onAsked: all.refresh()

    FocusScope {
        id: all

        // That of what follows, which another one starts anew.
        property string category
        // What is asked of the server; an empty one asks for all.
        property string genre
        property string year
        property string unseen
        property string sort: "title"
        // Whether the cards are those asked for: until they are, a failure is said.
        property bool answered: false

        readonly property bool failed: !answered && !works.loading && works.error !== ""
        // Not `visible`, which is false under the player too: the page would lose its height.
        readonly property bool full: grid.cards.length > 0 && !failed
        readonly property var orders: [
            { name: qsTr("A → Z"), value: "title" },
            { name: qsTr("Ajout récent"), value: "added" },
            { name: qsTr("Année de sortie"), value: "year" }
        ]
        // Where it stood among the rows before its last move.
        property real stood: 0

        function refresh() {
            if (all.category !== page.category) {
                all.category = page.category;
                all.genre = "";
                all.year = "";
                all.unseen = "";
                all.sort = "title";
                all.answered = false;
                head.focus = true;
                genres.focus = true;
            }
            if (all.category === "") {
                works.clear();
                filters.clear();
            } else {
                filters.filters(all.category);
                all.ask();
            }
        }

        // Other cards than those shown are wanted.
        function renew() {
            all.answered = false;
            all.ask();
        }

        function ask() {
            works.works({
                category: all.category,
                genre: all.genre,
                year: all.year,
                unseen: all.unseen,
                sort: all.sort
            });
        }

        // The lines of a menu: no filter, then one for each value.
        function lines(none, values) {
            return [{ name: none, value: "" }].concat(Array.from(values ?? [], value => ({ name: String(value), value: String(value) })));
        }

        // Hidden, the button is no place for the keyboard.
        onFailedChanged: {
            if (!all.failed && again.focus)
                head.focus = true;
        }
        objectName: "all"
        visible: page.category !== ""
        width: parent?.width ?? 0
        // However few the cards, the filters do not move under the pointer when they change.
        height: Math.max(grid.y + grid.height, page.height - 104 - Theme.margin)
        // A row above came or went: what is looked at stays in sight.
        onYChanged: {
            if (page.view.contentY > 0 && all.parent.y + all.stood < page.view.contentY + page.height / 2)
                page.view.shift(all.y - all.stood);
            all.stood = all.y;
        }

        ServerPage {
            id: works
            // Copies: what is taken as it is stays a view of the answer, and the card that had the
            // keyboard would be read in the next one.
            onAnswerChanged: {
                grid.show(Array.from(works.answer.works ?? [], work => Object.assign({}, work)), !all.answered);
                if (grid.cards.length === 0 && grid.focus)
                    head.focus = true;
            }
            onLoadingChanged: {
                if (!works.loading && works.error === "")
                    all.answered = true;
            }
        }

        ServerPage {
            id: filters
        }

        FocusScope {
            id: head
            x: Theme.margin
            width: parent.width - 2 * Theme.margin
            height: 80
            focus: true
            onActiveFocusChanged: {
                if (head.activeFocus)
                    page.view.arrive(head);
            }
            Keys.onDownPressed: event => {
                const to = all.failed ? again : all.full ? grid : null;
                event.accepted = to !== null;
                to?.forceActiveFocus();
            }

            Heading {
                width: parent.width
                text: {
                    if (page.category === "films")
                        return qsTr("Tous les films");
                    return page.category === "series" ? qsTr("Toutes les séries") : qsTr("Tous les animés");
                }
            }

            Row {
                y: 42
                spacing: 12

                Choice {
                    id: genres
                    objectName: "genre"
                    focus: true
                    label: qsTr("Genre")
                    text: value === "" ? label : value
                    lines: all.lines(qsTr("Tous les genres"), filters.answer.genres)
                    value: all.genre
                    narrows: value !== ""
                    KeyNavigation.right: years
                    onChosen: value => {
                        all.genre = value;
                        all.renew();
                    }
                }

                Choice {
                    id: years
                    objectName: "year"
                    label: qsTr("Année")
                    text: value === "" ? label : value
                    lines: all.lines(qsTr("Toutes les années"), filters.answer.years)
                    value: all.year
                    narrows: value !== ""
                    KeyNavigation.right: seen
                    onChosen: value => {
                        all.year = value;
                        all.renew();
                    }
                }

                Choice {
                    id: seen
                    objectName: "unseen"
                    label: qsTr("Pas encore vus")
                    text: label
                    lines: [
                        { name: qsTr("Vus ou non"), value: "" },
                        { name: label, value: "true" }
                    ]
                    value: all.unseen
                    narrows: value !== ""
                    KeyNavigation.right: order
                    onChosen: value => {
                        all.unseen = value;
                        all.renew();
                    }
                }
            }

            Choice {
                id: order
                objectName: "sort"
                anchors.right: parent.right
                y: 42
                menuWidth: 260
                label: qsTr("Trier")
                text: qsTr("Trier : %1").arg(all.orders.find(line => line.value === value).name)
                lines: all.orders
                value: all.sort
                onChosen: value => {
                    all.sort = value;
                    all.renew();
                }
            }
        }

        CardGrid {
            id: grid
            name: "grid"
            x: Theme.margin
            y: 102
            width: parent.width - 2 * Theme.margin
            height: all.full ? implicitHeight : 0
            visible: all.full
            view: page.view
            start: (all.parent?.y ?? 0) + all.y + y
            columns: Math.max(1, Math.floor((width + Theme.gutter) / (Theme.posterWidth + Theme.gutter)))
            lineHeight: Math.round(cardWidth * Theme.posterHeight / Theme.posterWidth) + Theme.pictureGap + 20 + Theme.lineGap + 18
            onOutAbove: head.forceActiveFocus()

            delegate: WorkPoster {
                required property int index

                width: grid.cardWidth
                work: grid.cards[index] ?? null
                onClicked: page.open(work.id)
            }
        }

        Column {
            x: Theme.margin
            y: grid.y + Theme.section
            width: grid.width
            spacing: Theme.buttonGap
            visible: !all.full

            Message {
                width: parent.width
                text: {
                    if (all.failed)
                        return works.error;
                    return all.answered ? qsTr("Aucun titre ne correspond à ces filtres") : qsTr("Chargement…");
                }
            }

            PillButton {
                id: again
                anchors.horizontalCenter: parent.horizontalCenter
                visible: all.failed
                text: qsTr("Réessayer")
                Keys.onUpPressed: head.forceActiveFocus()
                onClicked: {
                    head.forceActiveFocus();
                    all.renew();
                }
            }
        }
    }
}
