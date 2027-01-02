// A work as `WorkSummary` of the contract has it.
Poster {
    property var work: null

    title: work?.title ?? ""
    subtitle: String(work?.year ?? "")
    image: Server.image(work?.poster ?? "")
    seen: work?.seen ?? false
    mention: seen ? qsTr("Vu") : ""
}
