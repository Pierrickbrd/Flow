pragma ComponentBehavior: Bound

import QtQuick
import Flow

// Works as posters, as many to a line as the width takes.
CardGrid {
    id: grid

    signal open(string workId)

    // Of every category: each says its own.
    property bool mixed: false

    columns: Math.max(1, Math.floor((width + Theme.gutter) / (Theme.posterWidth + Theme.gutter)))
    lineHeight: Math.round(cardWidth * Theme.posterHeight / Theme.posterWidth) + Theme.pictureGap + 20 + Theme.lineGap + 18
    delegate: WorkPoster {
        required property int index

        width: grid.cardWidth
        work: grid.cards[index] ?? null
        mixed: grid.mixed
        onClicked: grid.open(work.id)
    }
}
