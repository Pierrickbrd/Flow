import Flow

// A work as `WorkSummary` of the contract has it.
Poster {
    property var work: null
    // Beside those of other categories.
    property bool mixed: false

    title: work?.title ?? ""
    subtitle: [mixed ? Words.kind(work?.category) : "", work?.year ?? ""].filter(word => word !== "").join(" · ")
    image: Server.image(work?.poster ?? "")
    seen: work?.seen ?? false
    mention: seen ? qsTr("Vu") : ""
}
