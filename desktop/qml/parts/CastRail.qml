pragma ComponentBehavior: Bound

import QtQuick
import Flow

// Who plays in a work, and whom: `cast` of the contract.
Rail {
    id: rail

    component Line: Text {
        width: parent?.width ?? 0
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
        maximumLineCount: 1
        textFormat: Text.PlainText
        font.family: Theme.textFont
    }

    title: qsTr("Distribution")
    pictureHeight: 150
    key: "name"
    delegate: Pressable {
        id: person

        required property var modelData

        width: 150
        height: role.y + role.height
        label: modelData.name
        pressable: false
        // The row is one stop, and its arrows go from one to the next.
        activeFocusOnTab: false
        Accessible.description: modelData.character

        Picture {
            id: photo
            width: 150
            height: 150
            radius: 75
            source: Server.image(person.modelData.profile ?? "")

            Icon {
                anchors.centerIn: parent
                visible: String(photo.source) === "" || photo.failed
                name: "person"
                size: 64
                color: Theme.inkFaint
            }

            FocusRing {
                parent: photo
                control: person
                around: 75
            }
        }

        Line {
            id: name
            y: photo.height + Theme.pictureGap
            height: 20
            text: person.modelData.name
            color: Theme.ink
            font.pixelSize: Theme.textSize
            font.weight: Font.DemiBold
        }

        Line {
            id: role
            y: name.y + name.height + Theme.lineGap
            height: 18
            text: person.modelData.character
            color: Theme.inkSoft
            font.pixelSize: Theme.smallSize
        }
    }
}
