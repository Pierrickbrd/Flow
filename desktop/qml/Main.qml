pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Window
import Flow

Window {
    id: window

    title: "Flow"
    width: 1440
    height: 900
    // Under these the header and the words over the pictures run into each other.
    minimumWidth: 960
    minimumHeight: 540
    visible: true
    color: Theme.paper

    // What `flow-desktop <files or folders>` was given, set before the window is built. Without
    // any, the server's pages are shown.
    property var paths: []
    readonly property bool local: paths.length > 0
    // The video of the server that was chosen, and whether one is.
    property bool chosen: false
    property url address
    property string videoId
    property string name
    // Where the video chosen was left.
    property double startAt
    // Whether mpv has somewhere to draw. It drops the picture of what is loaded before.
    property bool ready: false
    property bool blind: false
    // The last position has left, or has had its time.
    property bool gone: false
    // How long a closing window gives the server, in milliseconds.
    property int lastWaitTime: 1000

    function start() {
        if (player.files.length > 0)
            player.replay();
        else if (window.local)
            player.open(window.paths);
        else if (window.chosen)
            player.stream(window.address, window.name, window.startAt, catalogue.seenFrom(window.videoId));
    }

    // A video of the server, from `position`, in seconds.
    function play(id, title, position) {
        // The one played last was left later than the page on the screen may know.
        if (id === window.videoId && catalogue.knows(id))
            position = catalogue.progress[id]?.position ?? 0;
        window.address = catalogue.fileUrl(id);
        window.videoId = id;
        // Array.from: under Qt 6.4, the list is only a view of the catalogue's.
        window.name = Array.from(catalogue.videos).find(video => video.id === id)?.name ?? title;
        window.startAt = position;
        window.chosen = true;
        if (window.ready)
            window.start();
    }

    function leave() {
        window.gone = true;
        window.close();
    }

    // Another window may have moved on since the list was read.
    onActiveChanged: {
        if (window.active && shell.visible)
            catalogue.refresh();
    }

    // The window stays until the server has the last position, a second at most.
    onClosing: close => {
        if (window.gone)
            return;
        playback.keep();
        // And what the server could not take before.
        catalogue.send();
        if (catalogue.sending) {
            close.accepted = false;
            lastWait.start();
        }
    }

    Timer {
        id: lastWait
        interval: window.lastWaitTime
        onTriggered: window.leave()
    }

    Component.onCompleted: {
        if (!window.local)
            catalogue.reload();
    }

    Catalogue {
        id: catalogue
        onSendingChanged: {
            if (!catalogue.sending && lastWait.running)
                window.leave();
        }
        // The server reads the disk for its list: the pages asked after it know the new files.
        onLoadingChanged: {
            if (!catalogue.loading)
                shell.refresh();
        }
    }

    Player {
        id: player
    }

    // Always there, under the pages too: a video chosen has then nothing to wait for.
    VideoItem {
        objectName: "picture"
        anchors.fill: parent
        player: player
        // Said again if Qt has to rebuild the renderer.
        onReady: drawable => {
            window.ready = drawable;
            window.blind = !drawable;
            if (drawable)
                window.start();
        }
    }

    PlayerScreen {
        id: playback
        objectName: "playback"
        anchors.fill: parent
        visible: !shell.visible
        focus: visible
        player: player
        window: window
        blind: window.blind
        canLeave: !window.local
        onReached: (position, duration) => catalogue.keep(window.videoId, position, duration)
        onClosed: {
            player.stop();
            window.chosen = false;
            catalogue.refresh();
        }
    }

    FocusScope {
        id: shell
        anchors.fill: parent
        visible: !window.local && !window.chosen
        focus: visible

        // Every page open: those under the last are to be right once back on them.
        function refresh() {
            home.refresh();
            for (const page of pages.pages)
                page.refresh?.();
        }

        function open(id) {
            pages.push(id.startsWith("movie-") ? film : series, { workId: id });
        }

        // One search at a time: from a page opened there, back to it.
        function search() {
            if (pages.pages.some(page => page instanceof SearchPage)) {
                while (!(pages.current instanceof SearchPage))
                    pages.pop();
            } else {
                header.erase();
                pages.push(found);
            }
            header.enter();
        }

        // From the header; not to a page that has nothing for the keyboard.
        function enter() {
            if (pages.current?.enterable ?? true)
                pages.forceActiveFocus();
        }

        Keys.onUpPressed: header.enter()
        Keys.onEscapePressed: event => {
            // Held a little long, the key that leaves the video would leave the page too.
            if (!event.isAutoRepeat && pages.depth > 0)
                pages.pop();
        }

        Rectangle {
            anchors.fill: parent
            color: Theme.paper
        }

        PageStack {
            id: pages
            anchors.fill: parent
            focus: true

            CategoryPage {
                id: home
                anchors.fill: parent
                focus: true
                catalogue: catalogue
                category: header.category
                onPlay: (video, title, position) => window.play(video, title, position)
                onOpen: id => shell.open(id)
            }
        }

        Header {
            id: header
            width: parent.width
            clear: pages.current ? pages.current.atTop ?? false : home.atTop
            canGoBack: pages.depth > 0
            onBack: pages.pop()
            searching: pages.current instanceof SearchPage
            onSearched: shell.search()
            onEntered: pages.current.enter()
            onChosen: category => {
                while (pages.depth > 0)
                    pages.pop();
                header.category = category;
            }
            // Going back to the page brings its row in sight.
            onActiveFocusChanged: {
                const page = pages.current ?? home;
                if (header.activeFocus && page.last)
                    page.last = null;
            }
            Keys.onDownPressed: shell.enter()
            Keys.onUpPressed: {}
        }
    }

    Component {
        id: film

        FilmPage {
            anchors.fill: parent
            onPlay: (video, title, position) => window.play(video, title, position)
        }
    }

    Component {
        id: series

        SeriesPage {
            anchors.fill: parent
            onPlay: (video, title, position) => window.play(video, title, position)
        }
    }

    Component {
        id: found

        SearchPage {
            anchors.fill: parent
            catalogue: catalogue
            text: header.text
            onReady: {
                if (header.writing)
                    shell.enter();
            }
            onPlay: (video, title, position) => window.play(video, title, position)
            onOpen: id => shell.open(id)
        }
    }
}
