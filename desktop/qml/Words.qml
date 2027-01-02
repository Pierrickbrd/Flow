pragma Singleton

import QtQuick
import Flow

// What is written the same way on every screen.
QtObject {
    // "27 min", "2 h 26": a minute begun counts. Nothing for what has no length.
    function length(seconds) {
        const minutes = Math.ceil(seconds / 60);
        if (!(minutes > 0))
            return "";
        if (minutes < 60)
            return qsTr("%1 min").arg(minutes);
        const hours = qsTr("%1 h").arg(Math.floor(minutes / 60));
        return minutes % 60 === 0 ? hours : hours + " " + String(minutes % 60).padStart(2, "0");
    }

    // "S2 · É20"; nothing for a film, which has neither.
    function number(season, episode) {
        return season === null || episode === null ? "" : qsTr("S%1 · É%2").arg(season).arg(episode);
    }

    // What the button that plays says, from `resume` of a work; nothing when there is none.
    function resume(resume) {
        if (!resume)
            return "";
        return [resume.position > 0 ? qsTr("Reprendre") : qsTr("Lecture"), number(resume.season, resume.episode)].filter(word => word !== "").join(" ");
    }

    // The facts of a work, those that are known.
    function list(facts) {
        return facts.filter(fact => fact).join("   ·   ");
    }

    function years(work) {
        return work.endYear && work.endYear !== work.year ? work.year + " – " + work.endYear : String(work.year ?? "");
    }

    // Of a work, by its category in the contract.
    function kind(category) {
        if (category === "films")
            return qsTr("Film");
        if (category === "series")
            return qsTr("Série");
        return category === "animes" ? qsTr("Animé") : "";
    }

    function rating(work) {
        return work.rating === null ? "" : "★ " + work.rating.toFixed(1).replace(".", ",");
    }

    function certification(work) {
        return /^\d+$/.test(work.certification ?? "") ? work.certification + "+" : work.certification ?? "";
    }

    // "28 sept. 2006", from "2006-09-28"; nothing for anything else.
    function date(day) {
        const read = Date.fromLocaleString(Qt.locale("C"), day ?? "", "yyyy-MM-dd");
        return isNaN(read.getTime()) ? "" : read.toLocaleDateString(Qt.locale("fr_FR"), "d MMM yyyy");
    }
}
