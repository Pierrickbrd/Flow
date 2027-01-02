import QtQuick
import Flow

// What the server finds for words that are being written. They are asked for once they rest, or
// at once on Enter.
ServerPage {
    id: search

    // To be asked of the server: these words.
    signal sought(string words)
    // What was entered is answered, or cannot be.
    signal ready()

    // As they are being written.
    required property string words
    // How long they rest, in milliseconds.
    property int rest: 250

    readonly property string wanted: words.trim()
    // What the server was last asked, and what the answer kept was found for.
    property string asked
    property string answered
    // Until a request succeeds: what was found before is not what is asked now.
    property bool failed: false
    property bool entering: false
    readonly property Timer pause: Timer {
        interval: search.rest
        onTriggered: search.refresh()
    }

    function refresh() {
        search.pause.stop();
        search.asked = search.wanted;
        if (search.wanted !== "")
            search.sought(search.wanted);
        else
            search.clear();
        search.settle();
    }

    function enter() {
        search.entering = true;
        // After a failure, the same words are asked again.
        if (search.asked !== search.wanted || (search.failed && !search.loading))
            search.refresh();
        search.settle();
    }

    function settle() {
        if (search.loading)
            return;
        if (search.error === "")
            search.answered = search.asked;
        search.failed = search.error !== "" && (search.failed || search.answered !== search.asked);
        if (search.entering) {
            search.entering = false;
            search.ready();
        }
    }

    // Nothing is left of a search that was erased; another one waits for the end of the word.
    onWantedChanged: {
        search.entering = false;
        if (search.wanted === "")
            search.refresh();
        else
            search.pause.restart();
    }
    onLoadingChanged: search.settle()
}
