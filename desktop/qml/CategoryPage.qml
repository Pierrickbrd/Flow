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
        // The works shown, in the order of the server.
        property var cards: []

        readonly property bool failed: !answered && !works.loading && works.error !== ""
        // Not `visible`, which is false under the player too: the page would lose its height.
        readonly property bool full: cards.length > 0 && !failed
        readonly property var orders: [
            { name: qsTr("A → Z"), value: "title" },
            { name: qsTr("Ajout récent"), value: "added" },
            { name: qsTr("Année de sortie"), value: "year" }
        ]
        // Where it stood in the page before its last move.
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

        objectName: "all"
        visible: page.category !== ""
        width: parent?.width ?? 0
        // However few the cards, the filters do not move under the pointer when they change.
        height: Math.max(body.y + body.height, page.height - 104 - Theme.margin)
        // A row above came or went: what is looked at stays in sight.
        onYChanged: {
            if (page.view.contentY > 0 && all.stood < page.view.contentY + page.height / 2)
                page.shift(all.y - all.stood);
            all.stood = all.y;
        }

        ServerPage {
            id: works
            // Copies: what is taken as it is stays a view of the answer, and the card that had the
            // keyboard would be read in the next one.
            onAnswerChanged: grid.show(Array.from(works.answer.works ?? [], work => Object.assign({}, work)))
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
                    page.arrive(head);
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

        Item {
            id: body

            // In the page, and how far the page has run past it.
            readonly property real start: (all.parent?.y ?? 0) + all.y + y
            readonly property real past: Math.max(0, Math.min(page.view.contentY - start, height - grid.height))

            x: Theme.margin
            y: 102
            width: parent.width - 2 * Theme.margin
            height: all.full ? Math.ceil(grid.count / grid.columns) * grid.cellHeight - Theme.section : 0

            // As tall as the window at most, and always in it: only the cards in sight are
            // built, and it runs with the page, never by itself.
            GridView {
                id: grid

                readonly property int columns: Math.max(1, Math.floor((body.width + Theme.gutter) / (Theme.posterWidth + Theme.gutter)))
                property bool renewing: false

                // The card the keyboard was on keeps it while it is among the new ones.
                function show(cards) {
                    const index = grid.currentIndex;
                    const was = all.cards[index]?.id;
                    grid.renewing = true;
                    all.cards = cards;
                    grid.forceLayout();
                    const at = all.answered ? cards.findIndex(card => card.id === was) : 0;
                    grid.currentIndex = at >= 0 ? at : Math.max(0, Math.min(index, cards.length - 1));
                    grid.renewing = false;
                    if (cards.length === 0 && grid.focus)
                        head.focus = true;
                }

                // The wheel left the current card behind: one in sight takes its place.
                function follow() {
                    const row = Math.floor(grid.currentIndex / grid.columns);
                    const run = page.view.contentY - body.start;
                    const first = Math.ceil((run + 80) / grid.cellHeight);
                    const last = Math.floor((run + page.height + Theme.section) / grid.cellHeight) - 1;
                    const to = Math.max(0, Math.min(Math.max(first, Math.min(row, last)), Math.ceil(grid.count / grid.columns) - 1));
                    if (to === row || grid.count === 0)
                        return;
                    grid.renewing = true;
                    grid.currentIndex = Math.min(grid.currentIndex + (to - row) * grid.columns, grid.count - 1);
                    grid.renewing = false;
                }

                objectName: "grid"
                y: body.past
                // A pixel more: a division must not lose the last column.
                width: columns * cellWidth + 1
                height: Math.min(body.height, page.height)
                visible: all.full
                cellWidth: Math.floor((body.width + Theme.gutter) / columns)
                cellHeight: Math.round((cellWidth - Theme.gutter) * Theme.posterHeight / Theme.posterWidth) + Theme.pictureGap + 20 + Theme.lineGap + 18 + Theme.section
                interactive: false
                keyNavigationEnabled: true
                highlightFollowsCurrentItem: false
                activeFocusOnTab: true
                // A number: the cards that stay are not built again when the answer changes.
                model: all.cards.length
                // Whatever moved one of the two, they go together.
                onYChanged: contentY = y
                onContentYChanged: contentY = y
                onActiveFocusChanged: {
                    if (grid.activeFocus)
                        page.arrive(grid, grid.currentItem);
                }
                onCurrentIndexChanged: {
                    if (grid.activeFocus && !grid.renewing)
                        page.reveal(grid.currentItem);
                }
                // Out of its first line.
                Keys.onUpPressed: event => {
                    event.accepted = grid.currentIndex < grid.columns;
                    if (event.accepted)
                        head.forceActiveFocus();
                }

                delegate: WorkPoster {
                    required property int index

                    width: GridView.view.cellWidth - Theme.gutter
                    work: all.cards[index] ?? null
                    onClicked: page.open(work.id)
                }
            }

            Connections {
                target: page.view
                function onMovementEnded() {
                    grid.follow();
                }
            }
        }

        Column {
            x: Theme.margin
            y: body.y + Theme.section
            width: body.width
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
