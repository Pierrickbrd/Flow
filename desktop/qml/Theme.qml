pragma Singleton

import QtQuick
import Flow

// What every screen draws with: the Lagon palette, dark, the grid and the fonts.
QtObject {
    id: theme

    readonly property color paper: "#0b1010"
    readonly property color surface: "#131919"
    // `onPaper` and `on` in the palette: QML takes such names for signal handlers.
    readonly property color raised: "#192121"
    readonly property color rule: "#273231"
    readonly property color ink: "#e5ebea"
    readonly property color inkSoft: "#95a3a1"
    readonly property color inkFaint: "#677573"
    readonly property color accent: "#0cb5bc"
    readonly property color wash: "#0e2425"
    readonly property color inkOnAccent: "#061111"
    readonly property color lip: "#037278"

    // The sides of a screen, between cards, between sections.
    readonly property int margin: 56
    readonly property int gutter: 24
    readonly property int section: 48
    // A picture and its title, a title and what is under it, two buttons.
    readonly property int pictureGap: 12
    readonly property int lineGap: 4
    readonly property int buttonGap: 16

    readonly property int radius: 12
    readonly property int buttonSize: 44
    readonly property int posterWidth: 169
    readonly property int posterHeight: 254
    readonly property int wideWidth: 314
    readonly property int wideHeight: 177

    // Section titles, tabs and written titles, always in Bold; then everything else.
    readonly property string titleFont: barlow.name
    readonly property string textFont: inter.name
    readonly property string iconFont: icons.name

    readonly property int brandSize: 30
    readonly property int headingSize: 24
    readonly property int textSize: 15
    readonly property int smallSize: 13

    readonly property FontLoader barlow: FontLoader {
        source: "fonts/BarlowCondensed-Bold.ttf"
    }
    readonly property FontLoader inter: FontLoader {
        source: "fonts/Inter.ttf"
    }
    readonly property FontLoader icons: FontLoader {
        source: "fonts/MaterialIconsRound-Regular.otf"
    }
}
