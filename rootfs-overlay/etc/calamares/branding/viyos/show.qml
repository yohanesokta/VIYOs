import QtQuick 2.0
import calamares.slideshow 1.0

Presentation {
    id: presentation

    function onActivate() {
    }

    function onLeave() {
    }

    Slide {
        Rectangle {
            anchors.fill: parent
            color: "#1b1e24"

            Column {
                anchors.centerIn: parent
                spacing: 18

                Image {
                    source: "viyos.svg"
                    width: 140
                    height: 140
                    fillMode: Image.PreserveAspectFit
                    anchors.horizontalCenter: parent.horizontalCenter
                }

                Text {
                    text: "Installing VIYOs..."
                    color: "#ffffff"
                    font.pixelSize: 22
                    font.bold: true
                    anchors.horizontalCenter: parent.horizontalCenter
                }

                Text {
                    text: "Debian-based Linux powered by runitrs (no systemd)."
                    color: "#9aa5b4"
                    font.pixelSize: 14
                    anchors.horizontalCenter: parent.horizontalCenter
                }
            }
        }
    }
}
