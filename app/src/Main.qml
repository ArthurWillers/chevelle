import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

ApplicationWindow {
    id: win
    width: 1080
    height: 720
    minimumWidth: 760
    minimumHeight: 520
    visible: true
    title: "Chevelle"
    color: theme.background

    Material.theme: theme.light ? Material.Light : Material.Dark
    Material.accent: theme.accent
    Material.background: theme.background
    Material.foreground: theme.foreground

    readonly property bool rightToLeft: Qt.application.layoutDirection === Qt.RightToLeft
    // 0 = Collection, 1 = Identify & Tag, 2 = Discs, 3 = Download
    property int mode: 0
    readonly property bool typing: folderDialog.opened || downloadUrlField.activeFocus || downloadDestField.activeFocus

    Component.onCompleted: backend.refreshDrives()

    Shortcut { sequence: "?"; enabled: !win.typing; onActivated: help.opened ? help.close() : help.open() }
    Shortcut { sequence: "Q"; enabled: !win.typing; onActivated: Qt.quit() }
    Shortcut { sequence: "O"; enabled: !win.typing; onActivated: folderDialog.open() }
    Shortcut { sequence: "1"; enabled: !win.typing; onActivated: win.mode = 0 }
    Shortcut { sequence: "2"; enabled: !win.typing; onActivated: win.mode = 1 }
    Shortcut { sequence: "3"; enabled: !win.typing; onActivated: win.mode = 2 }
    Shortcut { sequence: "4"; enabled: !win.typing; onActivated: win.mode = 3 }
    Shortcut { sequence: "I"; enabled: !win.typing && backend.folderPath !== ""; onActivated: { win.mode = 1; backend.identifyCollection() } }
    Shortcut { sequence: "A"; enabled: !win.typing && backend.canApplyTags; onActivated: backend.applyTags() }
    Shortcut { sequence: "M"; enabled: !win.typing; onActivated: backend.toggleSplitMode() }
    Shortcut { sequences: [StandardKey.Undo]; enabled: !win.typing && backend.canUndoTags; onActivated: backend.undoTags() }

    Item {
        anchors.fill: parent
        LayoutMirroring.enabled: win.rightToLeft
        LayoutMirroring.childrenInherit: true

        ColumnLayout {
            anchors.fill: parent
            spacing: 0

            // Top bar: navigation, folder open, and local optical drive status
            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: 56
                color: theme.colors.lighter_background || theme.background

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 16
                    anchors.rightMargin: 16
                    spacing: 10

                    Button {
                        id: openButton
                        objectName: "openButton"
                        text: qsTr("Open Folder")
                        highlighted: true
                        Material.roundedScale: theme.radius
                        focusPolicy: Qt.NoFocus
                        onClicked: folderDialog.open()
                        contentItem: Label {
                            text: openButton.text
                            font: openButton.font
                            color: theme.accentForeground
                            horizontalAlignment: Text.AlignHCenter
                            verticalAlignment: Text.AlignVCenter
                        }
                    }

                    Button {
                        objectName: "tabCollection"
                        text: qsTr("Collection")
                        flat: win.mode !== 0
                        Material.roundedScale: theme.radius
                        focusPolicy: Qt.NoFocus
                        onClicked: win.mode = 0
                    }

                    Button {
                        objectName: "tabIdentify"
                        text: qsTr("Identify and Tag")
                        flat: win.mode !== 1
                        Material.roundedScale: theme.radius
                        focusPolicy: Qt.NoFocus
                        onClicked: win.mode = 1
                    }

                    Button {
                        objectName: "tabDiscs"
                        text: qsTr("Discs")
                        flat: win.mode !== 2
                        Material.roundedScale: theme.radius
                        focusPolicy: Qt.NoFocus
                        onClicked: win.mode = 2
                    }

                    Button {
                        objectName: "tabDownload"
                        text: qsTr("Download")
                        flat: win.mode !== 3
                        Material.roundedScale: theme.radius
                        focusPolicy: Qt.NoFocus
                        onClicked: win.mode = 3
                    }

                    Item { Layout.fillWidth: true }

                    Label {
                        objectName: "driveStatus"
                        text: backend.hasLocalDrive
                              ? qsTr("Drive: %1").arg(backend.primaryDrive)
                              : qsTr("No local drive — ready for server TUI")
                        color: backend.hasLocalDrive ? theme.accent : (theme.colors.muted || theme.foreground)
                        font.pixelSize: 13
                    }
                }
            }

            // Main content area
            StackLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                currentIndex: win.mode

                // Page 0: Collection overview
                Item {
                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 20
                        spacing: 12

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 12

                            Label {
                                Layout.fillWidth: true
                                text: backend.folderPath !== ""
                                      ? backend.folderPath
                                      : qsTr("Press O to open an audio folder")
                                font.pixelSize: 16
                                font.bold: true
                                elide: Text.ElideMiddle
                            }

                            Button {
                                objectName: "identifyButton"
                                text: qsTr("Identify")
                                enabled: backend.folderPath !== "" && !backend.busy
                                Material.roundedScale: theme.radius
                                focusPolicy: Qt.NoFocus
                                onClicked: {
                                    win.mode = 1
                                    backend.identifyCollection()
                                }
                            }
                        }

                        Rectangle {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            radius: theme.radius
                            color: theme.colors.lighter_background || theme.background

                            ListView {
                                id: trackList
                                objectName: "trackList"
                                anchors.fill: parent
                                anchors.margins: 8
                                clip: true
                                model: backend.tracks
                                spacing: 4
                                delegate: Rectangle {
                                    required property var modelData
                                    width: ListView.view.width
                                    height: 44
                                    radius: Math.min(4, theme.radius)
                                    color: "transparent"

                                    RowLayout {
                                        anchors.fill: parent
                                        anchors.leftMargin: 12
                                        anchors.rightMargin: 12
                                        spacing: 12

                                        Label {
                                            Layout.preferredWidth: 96
                                            text: modelData.tagState
                                            color: theme.accent
                                            font.bold: true
                                            font.pixelSize: 12
                                        }

                                        Label {
                                            Layout.fillWidth: true
                                            text: modelData.title !== "" ? modelData.title : modelData.filename
                                            elide: Text.ElideRight
                                        }

                                        Label {
                                            Layout.preferredWidth: 200
                                            text: modelData.album
                                            color: theme.colors.muted || theme.foreground
                                            elide: Text.ElideRight
                                        }

                                        Label {
                                            text: modelData.duration
                                            color: theme.colors.muted || theme.foreground
                                        }
                                    }
                                }
                            }

                            Label {
                                anchors.centerIn: parent
                                visible: trackList.count === 0
                                text: qsTr("No audio tracks loaded")
                                color: theme.colors.muted || theme.foreground
                            }
                        }
                    }
                }

                // Page 1: Identify & Tag (cover preview + before/after + ambiguity picker)
                Item {
                    RowLayout {
                        anchors.fill: parent
                        anchors.margins: 20
                        spacing: 16

                        // Left pane: large cover art + album summary + warnings
                        Rectangle {
                            Layout.preferredWidth: 280
                            Layout.fillHeight: true
                            radius: theme.radius
                            color: theme.colors.lighter_background || theme.background

                            ColumnLayout {
                                anchors.fill: parent
                                anchors.margins: 16
                                spacing: 12

                                Rectangle {
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 240
                                    radius: theme.radius
                                    color: theme.background
                                    border.color: theme.colors.selection

                                    Image {
                                        anchors.fill: parent
                                        anchors.margins: 4
                                        fillMode: Image.PreserveAspectFit
                                        source: backend.coverUrl
                                        visible: backend.coverUrl !== ""
                                    }

                                    Label {
                                        anchors.centerIn: parent
                                        visible: backend.coverUrl === ""
                                        text: qsTr("No cover art")
                                        color: theme.colors.muted || theme.foreground
                                    }
                                }

                                Label {
                                    Layout.fillWidth: true
                                    text: backend.albumTitle !== "" ? backend.albumTitle : qsTr("No album selected")
                                    font.pixelSize: 16
                                    font.bold: true
                                    wrapMode: Text.Wrap
                                }

                                Label {
                                    Layout.fillWidth: true
                                    text: backend.albumArtist !== ""
                                          ? (backend.albumYear !== "" ? backend.albumArtist + " (" + backend.albumYear + ")" : backend.albumArtist)
                                          : ""
                                    color: theme.colors.muted || theme.foreground
                                    wrapMode: Text.Wrap
                                }

                                Label {
                                    Layout.fillWidth: true
                                    visible: backend.unmatchedFiles.length > 0
                                    text: qsTr("%Ln unmatched files", "", backend.unmatchedFiles.length)
                                    color: theme.colors.red || theme.accent
                                    font.bold: true
                                }

                                Label {
                                    Layout.fillWidth: true
                                    visible: backend.missingTracks.length > 0
                                    text: qsTr("%Ln missing tracks", "", backend.missingTracks.length)
                                    color: theme.colors.yellow || theme.accent
                                    font.bold: true
                                }

                                Item { Layout.fillHeight: true }

                                Button {
                                    id: applyButton
                                    objectName: "applyButton"
                                    Layout.fillWidth: true
                                    text: qsTr("Apply Tags")
                                    highlighted: true
                                    enabled: backend.canApplyTags && !backend.busy
                                    Material.roundedScale: theme.radius
                                    focusPolicy: Qt.NoFocus
                                    onClicked: backend.applyTags()
                                    contentItem: Label {
                                        text: applyButton.text
                                        font: applyButton.font
                                        color: theme.accentForeground
                                        horizontalAlignment: Text.AlignHCenter
                                        verticalAlignment: Text.AlignVCenter
                                    }
                                }

                                Button {
                                    objectName: "undoButton"
                                    Layout.fillWidth: true
                                    text: qsTr("Undo Last Tagging")
                                    enabled: backend.canUndoTags && !backend.busy
                                    Material.roundedScale: theme.radius
                                    focusPolicy: Qt.NoFocus
                                    onClicked: backend.undoTags()
                                }
                            }
                        }

                        // Right pane: candidate picker (on ambiguity) + before/after preview
                        ColumnLayout {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            spacing: 12

                            Label {
                                Layout.fillWidth: true
                                visible: backend.candidates.length > 0 && backend.identifyDecision === "ambiguous"
                                text: qsTr("Multiple albums found — choose the canonical release")
                                font.bold: true
                                color: theme.accent
                            }

                            ListView {
                                objectName: "candidateList"
                                Layout.fillWidth: true
                                Layout.preferredHeight: backend.identifyDecision === "ambiguous" ? 180 : 0
                                visible: backend.identifyDecision === "ambiguous"
                                clip: true
                                model: backend.candidates
                                spacing: 4
                                delegate: Rectangle {
                                    required property var modelData
                                    width: ListView.view.width
                                    height: 44
                                    radius: Math.min(4, theme.radius)
                                    color: theme.colors.lighter_background || theme.background

                                    RowLayout {
                                        anchors.fill: parent
                                        anchors.leftMargin: 12
                                        anchors.rightMargin: 12
                                        spacing: 12

                                        Label {
                                            Layout.fillWidth: true
                                            text: modelData.title + " — " + modelData.artist + " (" + modelData.date + ")"
                                            elide: Text.ElideRight
                                        }

                                        Button {
                                            text: qsTr("Select")
                                            Material.roundedScale: theme.radius
                                            focusPolicy: Qt.NoFocus
                                            onClicked: backend.chooseCandidate(modelData.releaseMbid)
                                        }
                                    }
                                }
                            }

                            Label {
                                text: qsTr("Before / After Preview")
                                font.bold: true
                            }

                            Rectangle {
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                radius: theme.radius
                                color: theme.colors.lighter_background || theme.background

                                ListView {
                                    id: previewList
                                    objectName: "previewList"
                                    anchors.fill: parent
                                    anchors.margins: 8
                                    clip: true
                                    model: backend.tagPreview
                                    spacing: 6
                                    delegate: Rectangle {
                                        required property var modelData
                                        width: ListView.view.width
                                        height: 52
                                        radius: Math.min(4, theme.radius)
                                        color: "transparent"

                                        ColumnLayout {
                                            anchors.fill: parent
                                            anchors.leftMargin: 10
                                            anchors.rightMargin: 10
                                            spacing: 2

                                            Label {
                                                Layout.fillWidth: true
                                                text: modelData.trackNum + "  " + modelData.file
                                                font.bold: true
                                                elide: Text.ElideRight
                                            }
                                            Label {
                                                Layout.fillWidth: true
                                                text: (modelData.beforeTitle !== "" ? modelData.beforeTitle : "-") + " -> " + modelData.afterTitle
                                                color: theme.colors.muted || theme.foreground
                                                elide: Text.ElideRight
                                            }
                                        }
                                    }
                                }

                                Label {
                                    anchors.centerIn: parent
                                    visible: previewList.count === 0
                                    text: qsTr("Press I to identify the collection")
                                    color: theme.colors.muted || theme.foreground
                                }
                            }
                        }
                    }
                }

                // Page 2: Disc plan
                Item {
                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 20
                        spacing: 12

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 12

                            Label {
                                Layout.fillWidth: true
                                text: backend.splitMode === "sequential"
                                      ? qsTr("Split mode: Sequential")
                                      : qsTr("Split mode: Fill Gaps")
                                font.pixelSize: 16
                                font.bold: true
                            }

                            Button {
                                objectName: "modeButton"
                                text: qsTr("Switch Split Mode")
                                Material.roundedScale: theme.radius
                                focusPolicy: Qt.NoFocus
                                onClicked: backend.toggleSplitMode()
                            }
                        }

                        Rectangle {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            radius: theme.radius
                            color: theme.colors.lighter_background || theme.background

                            ListView {
                                id: discList
                                objectName: "discList"
                                anchors.fill: parent
                                anchors.margins: 12
                                clip: true
                                model: backend.discs
                                spacing: 10
                                delegate: Rectangle {
                                    required property var modelData
                                    width: ListView.view.width
                                    height: 64
                                    radius: theme.radius
                                    color: theme.background
                                    border.color: theme.colors.selection

                                    RowLayout {
                                        anchors.fill: parent
                                        anchors.leftMargin: 16
                                        anchors.rightMargin: 16
                                        spacing: 12

                                        Label {
                                            text: qsTr("CD %1").arg(modelData.id)
                                            font.bold: true
                                            color: theme.accent
                                        }

                                        Label {
                                            Layout.fillWidth: true
                                            text: qsTr("%Ln tracks", "", modelData.trackCount)
                                        }

                                        Label {
                                            text: modelData.totalFormatted + (modelData.overflow ? " [OVERFLOW]" : (modelData.nearLimit ? " [NEAR LIMIT]" : " [OK]"))
                                            font.bold: true
                                        }
                                    }
                                }
                            }

                            Label {
                                anchors.centerIn: parent
                                visible: discList.count === 0
                                text: qsTr("No discs planned yet")
                                color: theme.colors.muted || theme.foreground
                            }
                        }
                    }
                }

                // Page 3: Download audio / playlists via yt-dlp core
                Item {
                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 20
                        spacing: 12

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 10

                            TextField {
                                id: downloadUrlField
                                objectName: "downloadUrlField"
                                Layout.fillWidth: true
                                placeholderText: qsTr("Audio or playlist URL (https://...)")
                                onAccepted: backend.probeDownload(text)
                            }

                            Button {
                                objectName: "probeButton"
                                text: qsTr("Probe URL")
                                enabled: downloadUrlField.text.trim() !== "" && !backend.busy
                                Material.roundedScale: theme.radius
                                focusPolicy: Qt.NoFocus
                                onClicked: backend.probeDownload(downloadUrlField.text)
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 10

                            TextField {
                                id: downloadDestField
                                objectName: "downloadDestField"
                                Layout.fillWidth: true
                                text: backend.downloadDest
                                placeholderText: qsTr("Download folder")
                            }

                            Button {
                                objectName: "formatButton"
                                text: qsTr("Format: %1").arg(backend.downloadFormat)
                                Material.roundedScale: theme.radius
                                focusPolicy: Qt.NoFocus
                                onClicked: backend.cycleDownloadFormat()
                            }

                            Button {
                                id: downloadStartButton
                                objectName: "downloadStartButton"
                                text: qsTr("Download Selected")
                                highlighted: true
                                enabled: downloadUrlField.text.trim() !== "" && !backend.busy
                                Material.roundedScale: theme.radius
                                focusPolicy: Qt.NoFocus
                                onClicked: backend.startDownload(downloadUrlField.text, downloadDestField.text)
                                contentItem: Label {
                                    text: downloadStartButton.text
                                    font: downloadStartButton.font
                                    color: theme.accentForeground
                                    horizontalAlignment: Text.AlignHCenter
                                    verticalAlignment: Text.AlignVCenter
                                }
                            }
                        }

                        Label {
                            Layout.fillWidth: true
                            visible: backend.downloadError !== ""
                            text: backend.downloadError
                            color: theme.colors.red || theme.accent
                            wrapMode: Text.Wrap
                        }

                        ProgressBar {
                            Layout.fillWidth: true
                            visible: backend.busy || backend.downloadDoneDir !== ""
                            indeterminate: backend.busy
                            value: backend.downloadDoneDir !== "" ? 1.0 : 0.0
                        }

                        Rectangle {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            radius: theme.radius
                            color: theme.colors.lighter_background || theme.background

                            ListView {
                                id: downloadList
                                objectName: "downloadList"
                                anchors.fill: parent
                                anchors.margins: 8
                                clip: true
                                model: backend.downloadItems
                                spacing: 4
                                delegate: Rectangle {
                                    required property var modelData
                                    width: ListView.view.width
                                    height: 44
                                    radius: Math.min(4, theme.radius)
                                    color: "transparent"

                                    RowLayout {
                                        anchors.fill: parent
                                        anchors.leftMargin: 8
                                        anchors.rightMargin: 12
                                        spacing: 10

                                        CheckBox {
                                            checked: modelData.selected
                                            focusPolicy: Qt.NoFocus
                                            onToggled: backend.toggleDownloadItem(modelData.index)
                                        }

                                        Label {
                                            Layout.fillWidth: true
                                            text: modelData.index + ". " + modelData.title
                                            elide: Text.ElideRight
                                        }

                                        Label {
                                            text: modelData.duration
                                            color: theme.colors.muted || theme.foreground
                                        }
                                    }
                                }
                            }

                            Label {
                                anchors.centerIn: parent
                                visible: downloadList.count === 0
                                text: qsTr("Paste a URL and press Probe URL to inspect tracks")
                                color: theme.colors.muted || theme.foreground
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            visible: backend.downloadDoneDir !== ""
                            spacing: 12

                            Label {
                                Layout.fillWidth: true
                                text: qsTr("Saved to: %1").arg(backend.downloadDoneDir)
                                elide: Text.ElideMiddle
                            }

                            Button {
                                objectName: "openDownloadedButton"
                                text: qsTr("Open in Collection")
                                Material.roundedScale: theme.radius
                                focusPolicy: Qt.NoFocus
                                onClicked: {
                                    backend.openDownloadedInCollection()
                                    win.mode = 0
                                }
                            }
                        }
                    }
                }
            }

            // Status bar
            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: 32
                color: theme.colors.lighter_background || theme.background

                Label {
                    objectName: "statusLabel"
                    anchors.fill: parent
                    anchors.leftMargin: 16
                    anchors.rightMargin: 16
                    verticalAlignment: Text.AlignVCenter
                    text: backend.statusMessage !== "" ? backend.statusMessage : qsTr("Ready")
                    color: theme.colors.muted || theme.foreground
                    elide: Text.ElideRight
                }
            }
        }
    }

    Dialog {
        id: folderDialog
        objectName: "folderDialog"
        anchors.centerIn: Overlay.overlay
        modal: true
        title: qsTr("Open Audio Folder")
        Material.roundedScale: theme.radius
        background: Rectangle {
            color: theme.background
            border.color: theme.colors.selection
            radius: theme.radius
        }
        standardButtons: Dialog.Ok | Dialog.Cancel
        onOpened: {
            folderField.text = backend.folderPath
            folderField.forceActiveFocus()
        }
        onAccepted: if (folderField.text.trim() !== "") {
            backend.openFolder(folderField.text.trim())
        }

        Item {
            implicitWidth: 420
            implicitHeight: folderField.implicitHeight
            LayoutMirroring.enabled: win.rightToLeft
            LayoutMirroring.childrenInherit: true

            TextField {
                id: folderField
                objectName: "folderField"
                anchors.fill: parent
                placeholderText: qsTr("Folder path")
                onAccepted: folderDialog.accept()
            }
        }
    }

    Popup {
        id: help
        objectName: "help"
        anchors.centerIn: Overlay.overlay
        modal: true
        focus: true
        padding: 24
        background: Rectangle {
            color: theme.background
            border.color: theme.colors.selection
            radius: theme.radius
        }

        ColumnLayout {
            spacing: 8
            LayoutMirroring.enabled: win.rightToLeft
            LayoutMirroring.childrenInherit: true

            Repeater {
                model: [
                    { keys: "O", action: qsTr("Open audio folder") },
                    { keys: "1 / 2 / 3 / 4", action: qsTr("Switch between Collection, Identify, Discs, and Download") },
                    { keys: "I", action: qsTr("Identify collection") },
                    { keys: "A", action: qsTr("Apply reviewed tags") },
                    { keys: "M", action: qsTr("Switch split mode") },
                    { keys: "Ctrl+Z", action: qsTr("Undo last tagging") },
                    { keys: "?", action: qsTr("Show or hide the shortcuts") },
                    { keys: "Q", action: qsTr("Quit") }
                ]
                delegate: RowLayout {
                    required property var modelData
                    spacing: 24

                    Label {
                        Layout.preferredWidth: 84
                        text: modelData.keys
                        color: theme.accent
                        font.bold: true
                    }
                    Label { text: modelData.action }
                }
            }
        }
    }
}
