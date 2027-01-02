pragma Singleton

import QtQuick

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
}
