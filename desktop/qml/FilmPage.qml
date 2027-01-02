import QtQuick
import Flow

// The page of a film: its poster beside the words, then who made it and who plays in it.
WorkPage {
    id: page

    side: 356
    lift: 170
    band: 620
    across: 760
    rise: 360
    overviewLines: 99
    facts: there ? Words.list([work.year, Words.length(work.runtime * 60), Words.rating(work), Words.certification(work), work.genres.join(", ")]) : ""
    rows: [cast]
    // Not `visible`, which is false under the player too.
    rowsAt: Math.max(poster.y + poster.height, credits.y + (credits.text === "" ? 0 : credits.height)) + Theme.section

    Picture {
        id: poster
        parent: page.view.contentItem
        x: Theme.margin
        y: page.pictured - 320
        width: 260
        height: 390
        source: Server.image(page.work.poster ?? "")
        title: page.work.title ?? ""
    }

    Text {
        id: credits
        objectName: "credits"
        parent: page.view.contentItem
        x: page.side
        y: page.wordsEnd + 28
        width: Math.min(640, page.width - x - Theme.margin)
        visible: text !== ""
        wrapMode: Text.Wrap
        text: page.there && page.work.creators.length > 0 ? qsTr("Réalisation   %1").arg(page.work.creators.join(", ")) : ""
        textFormat: Text.PlainText
        color: Theme.inkSoft
        font.family: Theme.textFont
        font.pixelSize: Theme.smallSize
    }

    CastRail {
        id: cast
        objectName: "cast"
        width: page.width
        model: page.work.cast ?? []
        onActiveFocusChanged: {
            if (cast.activeFocus)
                page.view.arrive(cast);
        }
    }
}
