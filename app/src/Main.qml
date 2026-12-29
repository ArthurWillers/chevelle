import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

ApplicationWindow {
    id: win
    width: 1140
    height: 740
    minimumWidth: 820
    minimumHeight: 540
    visible: true
    title: "Chevelle"
    color: theme.background

    Material.theme: theme.light ? Material.Light : Material.Dark
    Material.accent: theme.accent
    Material.background: theme.background
    Material.foreground: theme.foreground

    readonly property bool rightToLeft: Qt.application.layoutDirection === Qt.RightToLeft
    // Unified 5 sections matching the TUI: 0=Collection, 1=Tagging, 2=Discs, 3=Download, 4=Settings
    property int mode: 0
    property bool showApiKey: false
    readonly property bool typing: downloadUrlField.activeFocus || downloadDestField.activeFocus || usbDestField.activeFocus || cfgSourceField.activeFocus || cfgDownloadField.activeFocus || cfgApiKeyField.activeFocus || cfgCookiesField.activeFocus || cfgDeviceField.activeFocus
    readonly property color sidebarBg: theme.colors.dark_background || theme.background
    readonly property color surfaceBg: theme.colors.lighter_background || theme.background
    readonly property color borderCol: theme.colors.selection || theme.colors.muted || theme.foreground
    readonly property color mutedCol: theme.colors.dark_foreground || theme.colors.muted || theme.foreground

    Component.onCompleted: {
        backend.refreshDrives()
        backend.loadConfig()
    }

    Shortcut { sequence: "?"; enabled: !win.typing; onActivated: help.opened ? help.close() : help.open() }
    Shortcut { sequence: "Q"; enabled: !win.typing; onActivated: Qt.quit() }
    Shortcut { sequence: "O"; enabled: !win.typing; onActivated: backend.pickCollectionFolder() }
    Shortcut { sequence: "1"; enabled: !win.typing; onActivated: win.mode = 0 }
    Shortcut { sequence: "2"; enabled: !win.typing; onActivated: win.mode = 1 }
    Shortcut { sequence: "3"; enabled: !win.typing; onActivated: win.mode = 2 }
    Shortcut { sequence: "4"; enabled: !win.typing; onActivated: win.mode = 3 }
    Shortcut { sequence: "5"; enabled: !win.typing; onActivated: { win.mode = 4; backend.loadConfig() } }
    Shortcut { sequence: "I"; enabled: !win.typing && backend.folderPath !== ""; onActivated: { win.mode = 1; backend.identifyCollection() } }
    Shortcut { sequence: "A"; enabled: !win.typing && win.mode === 1 && backend.canApplyTags; onActivated: backend.applyTags() }
    Shortcut { sequence: "M"; enabled: !win.typing; onActivated: backend.toggleSplitMode() }
    Shortcut { sequences: [StandardKey.Undo]; enabled: !win.typing && backend.canUndoTags; onActivated: backend.undoTags() }

    Item {
        anchors.fill: parent
        LayoutMirroring.enabled: win.rightToLeft
        LayoutMirroring.childrenInherit: true

        RowLayout {
            anchors.fill: parent
            spacing: 0

            // ================================================================
            // Left Sidebar (T3 Code inspired: brand, 4 unified sections, status)
            // ================================================================
            Rectangle {
                Layout.preferredWidth: 236
                Layout.fillHeight: true
                color: win.sidebarBg

                ColumnLayout {
                    anchors.fill: parent
                    spacing: 0

                    // Discreet brand header with live Omarchy-themed logo tile
                    Item {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 72

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 14
                            anchors.rightMargin: 14
                            spacing: 12

                            Rectangle {
                                objectName: "sidebarLogoTile"
                                Layout.preferredWidth: 44
                                Layout.preferredHeight: 44
                                Layout.alignment: Qt.AlignVCenter
                                radius: Math.max(8, theme.radius)
                                color: theme.colors.darker_background || theme.background
                                border.color: theme.accent
                                border.width: 2

                                Image {
                                    anchors.centerIn: parent
                                    width: 38
                                    height: 38
                                    source: "qrc:/chevelle-logo.svg"
                                    fillMode: Image.PreserveAspectFit
                                    smooth: false
                                }
                            }

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 0

                                Label {
                                    text: "Chevelle"
                                    font.pixelSize: 15
                                    font.bold: true
                                }
                                Label {
                                    text: qsTr("Audio CD Mastering")
                                    font.pixelSize: 11
                                    color: win.mutedCol
                                }
                            }
                        }
                    }

                    Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: win.borderCol; opacity: 0.6 }

                    // Primary navigation (1..4)
                    ColumnLayout {
                        Layout.fillWidth: true
                        Layout.margins: 10
                        spacing: 4

                        Repeater {
                            model: [
                                { idx: 0, key: "1", icon: "▤", label: qsTr("Collection") },
                                { idx: 1, key: "2", icon: "◈", label: qsTr("Tagging") },
                                { idx: 2, key: "3", icon: "◎", label: qsTr("Discs") },
                                { idx: 3, key: "4", icon: "↓", label: qsTr("Download") },
                                { idx: 4, key: "5", icon: "⚙", label: qsTr("Settings") }
                            ]
                            delegate: Rectangle {
                                id: navItem
                                required property var modelData
                                readonly property bool active: win.mode === modelData.idx
                                objectName: "nav_" + modelData.idx
                                Layout.fillWidth: true
                                Layout.preferredHeight: 38
                                radius: Math.min(6, Math.max(4, theme.radius))
                                color: active ? theme.colors.selection : (navHover.hovered ? win.surfaceBg : "transparent")

                                Rectangle {
                                    visible: navItem.active
                                    width: 3
                                    height: 20
                                    radius: 2
                                    color: theme.accent
                                    anchors.verticalCenter: parent.verticalCenter
                                    anchors.left: parent.left
                                    anchors.leftMargin: 4
                                }

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 14
                                    anchors.rightMargin: 12
                                    spacing: 10

                                    Label {
                                        text: navItem.modelData.icon
                                        font.pixelSize: 14
                                        color: navItem.active ? theme.accent : win.mutedCol
                                    }
                                    Label {
                                        Layout.fillWidth: true
                                        text: navItem.modelData.label
                                        font.pixelSize: 13
                                        font.bold: navItem.active
                                        color: navItem.active ? theme.foreground : win.mutedCol
                                    }
                                    Label {
                                        text: navItem.modelData.key
                                        font.pixelSize: 11
                                        color: navItem.active ? theme.accent : win.mutedCol
                                    }
                                }

                                HoverHandler { id: navHover }
                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: win.mode = navItem.modelData.idx
                                }
                            }
                        }
                    }

                    Item { Layout.fillHeight: true }

                    Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: win.borderCol; opacity: 0.6 }

                    // Sidebar footer: optical drive & tool status
                    ColumnLayout {
                        Layout.fillWidth: true
                        Layout.margins: 14
                        spacing: 6

                        Label {
                            objectName: "driveStatus"
                            Layout.fillWidth: true
                            text: backend.hasLocalDrive
                                  ? qsTr("Drive: %1").arg(backend.primaryDrive)
                                  : qsTr("No local drive — ready for server TUI")
                            color: backend.hasLocalDrive ? (theme.colors.green || theme.accent) : win.mutedCol
                            font.pixelSize: 11
                            font.bold: backend.hasLocalDrive
                            wrapMode: Text.Wrap
                        }

                        Label {
                            Layout.fillWidth: true
                            text: "ffmpeg " + (backend.hasFfmpeg ? "[OK]" : "[--]")
                                  + " · wodim " + (backend.hasWodim ? "[OK]" : "[--]")
                            color: win.mutedCol
                            font.pixelSize: 11
                        }

                        Label {
                            Layout.fillWidth: true
                            text: "fpcalc " + (backend.hasFpcalc ? "[OK]" : "[--]")
                                  + " · yt-dlp " + (backend.hasYtDlp ? "[OK]" : "[--]")
                            color: win.mutedCol
                            font.pixelSize: 11
                        }
                    }
                }
            }

            // 1px vertical separator
            Rectangle { Layout.preferredWidth: 1; Layout.fillHeight: true; color: win.borderCol; opacity: 0.7 }

            // ================================================================
            // Main Workspace Area
            // ================================================================
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                // Clean top header bar with contextual primary action
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 60
                    color: theme.background

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 24
                        anchors.rightMargin: 24
                        spacing: 12

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2

                            Label {
                                text: win.mode === 0 ? qsTr("Collection")
                                    : win.mode === 1 ? qsTr("Tagging")
                                    : win.mode === 2 ? qsTr("Discs")
                                    : win.mode === 3 ? qsTr("Download")
                                    : qsTr("Settings")
                                font.pixelSize: 18
                                font.bold: true
                            }
                            Label {
                                Layout.fillWidth: true
                                text: win.mode === 3
                                      ? (backend.downloadTitle !== "" ? backend.downloadTitle : qsTr("Inspect a playlist first, pick tracks, and monitor live progress"))
                                      : win.mode === 4
                                        ? qsTr("All preferences saved to ~/.config/chevelle/config.toml")
                                        : (backend.folderPath !== "" ? backend.folderPath : qsTr("Press O to open an audio folder"))
                                font.pixelSize: 12
                                color: win.mutedCol
                                elide: Text.ElideMiddle
                            }
                        }

                        Button {
                            id: openButton
                            objectName: "openButton"
                            visible: win.mode === 0
                            text: qsTr("Open Folder")
                            highlighted: true
                            Material.roundedScale: theme.radius
                            focusPolicy: Qt.NoFocus
                            onClicked: backend.pickCollectionFolder()
                            contentItem: Label {
                                text: openButton.text
                                font: openButton.font
                                color: theme.accentForeground
                                horizontalAlignment: Text.AlignHCenter
                                verticalAlignment: Text.AlignVCenter
                            }
                        }

                        Button {
                            id: identifyButton
                            objectName: "identifyButton"
                            visible: win.mode === 1
                            text: qsTr("Identify")
                            highlighted: true
                            enabled: backend.folderPath !== "" && !backend.busy
                            Material.roundedScale: theme.radius
                            focusPolicy: Qt.NoFocus
                            onClicked: backend.identifyCollection()
                            contentItem: Label {
                                text: identifyButton.text
                                font: identifyButton.font
                                color: identifyButton.enabled ? theme.accentForeground : win.mutedCol
                                horizontalAlignment: Text.AlignHCenter
                                verticalAlignment: Text.AlignVCenter
                            }
                        }

                        Button {
                            objectName: "targetMediaButton"
                            visible: win.mode === 2
                            text: backend.targetMedia === "cd" ? qsTr("Target: Audio CD") : qsTr("Target: USB Pendrive")
                            Material.roundedScale: theme.radius
                            focusPolicy: Qt.NoFocus
                            onClicked: backend.toggleTargetMedia()
                        }

                        Button {
                            objectName: "modeButton"
                            visible: win.mode === 2 && backend.targetMedia === "cd"
                            text: qsTr("Switch Split Mode")
                            Material.roundedScale: theme.radius
                            focusPolicy: Qt.NoFocus
                            onClicked: backend.toggleSplitMode()
                        }

                        Button {
                            id: saveSettingsButton
                            objectName: "saveSettingsButton"
                            visible: win.mode === 4
                            text: qsTr("Save Settings")
                            highlighted: true
                            enabled: !backend.busy
                            Material.roundedScale: theme.radius
                            focusPolicy: Qt.NoFocus
                            onClicked: backend.saveConfig({
                                source_path: cfgSourceField.text,
                                download_dir: cfgDownloadField.text,
                                acoustid_api_key: cfgApiKeyField.text,
                                download_format: cfgFormatCombo.currentText,
                                download_quality: cfgQualityCombo.currentText,
                                download_playlist_subfolder: cfgSubfolderCheck.checked,
                                download_skip_existing: cfgSkipExistingCheck.checked,
                                download_cookies_browser: cfgCookiesField.text,
                                burn_device: cfgDeviceField.text,
                                burn_speed: parseInt(cfgSpeedCombo.currentText),
                                burn_eject: cfgEjectCheck.checked,
                                normalize_audio: cfgNormCheck.checked,
                                cd_text: cfgCdTextCheck.checked,
                                verify_after_burn: cfgVerifyCheck.checked,
                                split_mode: cfgSplitCombo.currentIndex === 1 ? "fill-gaps" : "sequential"
                            })
                            contentItem: Label {
                                text: saveSettingsButton.text
                                font: saveSettingsButton.font
                                color: saveSettingsButton.enabled ? theme.accentForeground : win.mutedCol
                                horizontalAlignment: Text.AlignHCenter
                                verticalAlignment: Text.AlignVCenter
                            }
                        }
                    }
                }

                Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: win.borderCol; opacity: 0.6 }

                // Pages
                StackLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    currentIndex: win.mode

                    // --------------------------------------------------------
                    // Page 0: Collection
                    // --------------------------------------------------------
                    Item {
                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: 24
                            spacing: 12

                            Rectangle {
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                radius: Math.max(4, theme.radius)
                                color: win.surfaceBg
                                border.color: win.borderCol
                                border.width: 1

                                ColumnLayout {
                                    anchors.fill: parent
                                    spacing: 0

                                    // Table header
                                    RowLayout {
                                        Layout.fillWidth: true
                                        Layout.preferredHeight: 34
                                        Layout.leftMargin: 16
                                        Layout.rightMargin: 16
                                        spacing: 12

                                        Label { Layout.preferredWidth: 96; text: qsTr("STATUS"); font.pixelSize: 11; font.bold: true; color: win.mutedCol }
                                        Label { Layout.fillWidth: true; text: qsTr("TRACK"); font.pixelSize: 11; font.bold: true; color: win.mutedCol }
                                        Label { Layout.preferredWidth: 200; text: qsTr("ALBUM"); font.pixelSize: 11; font.bold: true; color: win.mutedCol }
                                        Label { Layout.preferredWidth: 56; horizontalAlignment: Text.AlignRight; text: qsTr("TIME"); font.pixelSize: 11; font.bold: true; color: win.mutedCol }
                                    }

                                    Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: win.borderCol; opacity: 0.6 }

                                    Item {
                                        Layout.fillWidth: true
                                        Layout.fillHeight: true

                                        ListView {
                                            id: trackList
                                            objectName: "trackList"
                                            anchors.fill: parent
                                            clip: true
                                            model: backend.tracks
                                            delegate: Rectangle {
                                                required property var modelData
                                                width: ListView.view.width
                                                height: 44
                                                color: rowHover.hovered ? theme.colors.selection : "transparent"

                                                RowLayout {
                                                    anchors.fill: parent
                                                    anchors.leftMargin: 16
                                                    anchors.rightMargin: 16
                                                    spacing: 12

                                                    Label {
                                                        Layout.preferredWidth: 96
                                                        text: modelData.tagState
                                                        color: theme.accent
                                                        font.bold: true
                                                        font.pixelSize: 11
                                                    }
                                                    Label {
                                                        Layout.fillWidth: true
                                                        text: modelData.title !== "" ? modelData.title : modelData.filename
                                                        elide: Text.ElideRight
                                                    }
                                                    Label {
                                                        Layout.preferredWidth: 200
                                                        text: modelData.album
                                                        color: win.mutedCol
                                                        elide: Text.ElideRight
                                                    }
                                                    Label {
                                                        Layout.preferredWidth: 56
                                                        horizontalAlignment: Text.AlignRight
                                                        text: modelData.duration
                                                        color: win.mutedCol
                                                    }
                                                }

                                                Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: win.borderCol; opacity: 0.25 }
                                                HoverHandler { id: rowHover }
                                            }
                                        }

                                        Label {
                                            anchors.centerIn: parent
                                            visible: trackList.count === 0
                                            text: qsTr("No audio tracks loaded")
                                            color: win.mutedCol
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // --------------------------------------------------------
                    // Page 1: Tagging (cover + canonical candidate picker + before/after)
                    // --------------------------------------------------------
                    Item {
                        RowLayout {
                            anchors.fill: parent
                            anchors.margins: 24
                            spacing: 20

                            Rectangle {
                                Layout.preferredWidth: 276
                                Layout.fillHeight: true
                                radius: Math.max(4, theme.radius)
                                color: win.surfaceBg
                                border.color: win.borderCol
                                border.width: 1

                                ColumnLayout {
                                    anchors.fill: parent
                                    anchors.margins: 16
                                    spacing: 10

                                    Rectangle {
                                        Layout.fillWidth: true
                                        Layout.preferredHeight: 236
                                        radius: Math.max(4, theme.radius)
                                        color: theme.background
                                        border.color: win.borderCol
                                        border.width: 1
                                        clip: true

                                        Image {
                                            id: albumCoverImage
                                            objectName: "albumCoverImage"
                                            anchors.fill: parent
                                            anchors.margins: 4
                                            asynchronous: true
                                            cache: true
                                            fillMode: Image.PreserveAspectFit
                                            source: backend.activeCoverUrl
                                            visible: backend.activeCoverUrl !== "" && status === Image.Ready
                                        }

                                        ColumnLayout {
                                            anchors.centerIn: parent
                                            spacing: 8
                                            visible: backend.activeCoverUrl !== "" && albumCoverImage.status === Image.Loading

                                            BusyIndicator {
                                                Layout.alignment: Qt.AlignHCenter
                                                running: parent.visible
                                                implicitWidth: 28
                                                implicitHeight: 28
                                            }

                                            Label {
                                                Layout.alignment: Qt.AlignHCenter
                                                text: qsTr("Loading cover art…")
                                                font.pixelSize: 11
                                                color: win.mutedCol
                                            }
                                        }

                                        Label {
                                            anchors.centerIn: parent
                                            width: parent.width - 24
                                            horizontalAlignment: Text.AlignHCenter
                                            wrapMode: Text.Wrap
                                            visible: backend.activeCoverUrl === "" || albumCoverImage.status === Image.Error
                                            text: backend.activeCoverUrl !== "" ? qsTr("No cover art available") : qsTr("No cover art")
                                            font.pixelSize: 12
                                            color: win.mutedCol
                                        }
                                    }

                                    Label {
                                        Layout.fillWidth: true
                                        visible: backend.previewingCandidate
                                        text: qsTr("Previewing candidate")
                                        font.pixelSize: 11
                                        font.bold: true
                                        color: theme.accent
                                    }

                                    Label {
                                        Layout.fillWidth: true
                                        text: backend.activeAlbumTitle !== "" ? backend.activeAlbumTitle : qsTr("No album selected")
                                        font.pixelSize: 15
                                        font.bold: true
                                        wrapMode: Text.Wrap
                                    }

                                    Label {
                                        Layout.fillWidth: true
                                        visible: backend.activeAlbumArtist !== ""
                                        text: backend.activeAlbumYear !== ""
                                              ? backend.activeAlbumArtist + " (" + backend.activeAlbumYear + ")"
                                              : backend.activeAlbumArtist
                                        font.pixelSize: 12
                                        color: win.mutedCol
                                        wrapMode: Text.Wrap
                                    }

                                    Label {
                                        Layout.fillWidth: true
                                        visible: backend.activeAlbumMeta !== ""
                                        text: backend.activeAlbumMeta
                                        font.pixelSize: 11
                                        color: win.mutedCol
                                        wrapMode: Text.Wrap
                                    }

                                    Button {
                                        objectName: "openMusicBrainzButton"
                                        Layout.fillWidth: true
                                        visible: backend.activeMusicBrainzUrl !== ""
                                        text: qsTr("Open on MusicBrainz")
                                        Material.roundedScale: theme.radius
                                        focusPolicy: Qt.NoFocus
                                        onClicked: Qt.openUrlExternally(backend.activeMusicBrainzUrl)
                                    }

                                    Label {
                                        Layout.fillWidth: true
                                        visible: backend.unmatchedFiles.length > 0
                                        text: qsTr("%Ln unmatched files", "", backend.unmatchedFiles.length)
                                        color: theme.colors.red || theme.accent
                                        font.pixelSize: 12
                                        font.bold: true
                                    }

                                    Label {
                                        Layout.fillWidth: true
                                        visible: backend.missingTracks.length > 0
                                        text: qsTr("%Ln missing tracks", "", backend.missingTracks.length)
                                        color: theme.colors.yellow || theme.accent
                                        font.pixelSize: 12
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
                                            color: applyButton.enabled ? theme.accentForeground : win.mutedCol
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

                            ColumnLayout {
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                spacing: 12

                                // Active progress bar & stage label for Identify / Apply Tags
                                Rectangle {
                                    objectName: "taggingProgressBar"
                                    Layout.fillWidth: true
                                    visible: backend.identifyActive || backend.applyTagsActive
                                    implicitHeight: progressCol.implicitHeight + 20
                                    radius: Math.max(4, theme.radius)
                                    color: win.surfaceBg
                                    border.color: theme.accent
                                    border.width: 1

                                    ColumnLayout {
                                        id: progressCol
                                        anchors.fill: parent
                                        anchors.margins: 10
                                        spacing: 8

                                        Label {
                                            Layout.fillWidth: true
                                            text: backend.taggingStage !== "" ? backend.taggingStage : backend.statusMessage
                                            font.pixelSize: 12
                                            font.bold: true
                                            color: theme.foreground
                                            elide: Text.ElideRight
                                        }

                                        ProgressBar {
                                            Layout.fillWidth: true
                                            indeterminate: true
                                        }
                                    }
                                }

                                // Visible warnings & decision reason banner (e.g. missing fpcalc / invalid acoustid_api_key)
                                Rectangle {
                                    objectName: "identifyBanner"
                                    Layout.fillWidth: true
                                    visible: backend.identifyWarnings.length > 0 || backend.identifyReason !== ""
                                    implicitHeight: bannerCol.implicitHeight + 20
                                    radius: Math.max(4, theme.radius)
                                    color: win.surfaceBg
                                    border.color: theme.colors.yellow || theme.accent
                                    border.width: 1

                                    ColumnLayout {
                                        id: bannerCol
                                        anchors.fill: parent
                                        anchors.margins: 10
                                        spacing: 6

                                        Label {
                                            Layout.fillWidth: true
                                            visible: backend.identifyReason !== ""
                                            text: "[!] " + backend.identifyReason
                                            font.bold: true
                                            font.pixelSize: 12
                                            color: theme.colors.yellow || theme.accent
                                            wrapMode: Text.Wrap
                                        }

                                        Repeater {
                                            model: backend.identifyWarnings
                                            delegate: Label {
                                                required property string modelData
                                                Layout.fillWidth: true
                                                text: "• " + modelData
                                                font.pixelSize: 11
                                                color: win.mutedCol
                                                wrapMode: Text.Wrap
                                            }
                                        }

                                        Button {
                                            objectName: "openSettingsFromTaggingButton"
                                            visible: !backend.hasAcoustIdKey || backend.identifyWarnings.length > 0
                                            text: qsTr("Open Settings")
                                            Material.roundedScale: theme.radius
                                            focusPolicy: Qt.NoFocus
                                            onClicked: { win.mode = 4; backend.loadConfig() }
                                        }
                                    }
                                }

                                // Candidate selection takes full remaining height when ambiguous (no empty preview pane below)
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    Layout.fillHeight: true
                                    visible: backend.identifyDecision === "ambiguous" && backend.candidates.length > 0
                                    spacing: 8

                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 12

                                        Label {
                                            Layout.fillWidth: true
                                            text: qsTr("Multiple albums found — choose the canonical release")
                                            font.pixelSize: 13
                                            font.bold: true
                                            color: theme.accent
                                            elide: Text.ElideRight
                                        }

                                        Label {
                                            text: qsTr("%1 candidates — click to inspect cover & details, Select to confirm").arg(backend.candidates.length)
                                            font.pixelSize: 11
                                            color: win.mutedCol
                                        }
                                    }

                                    ListView {
                                        objectName: "candidateList"
                                        Layout.fillWidth: true
                                        Layout.fillHeight: true
                                        clip: true
                                        model: backend.candidates
                                        spacing: 8
                                        boundsBehavior: Flickable.StopAtBounds
                                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                                        delegate: Rectangle {
                                            required property var modelData
                                            required property int index
                                            property bool isFocused: backend.focusedCandidateIndex === index
                                            width: ListView.view.width - 6
                                            implicitHeight: candCol.implicitHeight + 20
                                            radius: Math.max(4, theme.radius)
                                            color: isFocused ? Qt.tint(win.surfaceBg, Qt.alpha(theme.accent, 0.14)) : win.surfaceBg
                                            border.color: isFocused ? theme.accent : win.borderCol
                                            border.width: isFocused ? 1.5 : 1

                                            MouseArea {
                                                anchors.fill: parent
                                                hoverEnabled: true
                                                cursorShape: Qt.PointingHandCursor
                                                onClicked: backend.focusCandidate(index)
                                            }

                                            RowLayout {
                                                anchors.fill: parent
                                                anchors.margins: 12
                                                spacing: 12

                                                ColumnLayout {
                                                    id: candCol
                                                    Layout.fillWidth: true
                                                    spacing: 4

                                                    RowLayout {
                                                        Layout.fillWidth: true
                                                        spacing: 8

                                                        Label {
                                                            Layout.fillWidth: true
                                                            text: modelData.title
                                                            font.pixelSize: 13
                                                            font.bold: true
                                                            color: theme.foreground
                                                            elide: Text.ElideRight
                                                        }

                                                        Label {
                                                            text: qsTr("Score %1").arg(modelData.score)
                                                            font.family: "monospace"
                                                            font.pixelSize: 11
                                                            font.bold: true
                                                            color: isFocused ? theme.accent : win.mutedCol
                                                        }
                                                    }

                                                    Label {
                                                        Layout.fillWidth: true
                                                        text: {
                                                            var parts = [];
                                                            if (modelData.artist) parts.push(modelData.artist);
                                                            if (modelData.date) parts.push(modelData.date);
                                                            if (modelData.metaSummary) parts.push(modelData.metaSummary);
                                                            return parts.join("  ·  ");
                                                        }
                                                        font.pixelSize: 11
                                                        color: win.mutedCol
                                                        elide: Text.ElideRight
                                                    }

                                                    Label {
                                                        Layout.fillWidth: true
                                                        visible: modelData.sampleTracksText !== ""
                                                        text: modelData.sampleTracksText
                                                        font.pixelSize: 11
                                                        color: theme.foreground
                                                        opacity: 0.72
                                                        elide: Text.ElideRight
                                                    }
                                                }

                                                RowLayout {
                                                    Layout.alignment: Qt.AlignVCenter
                                                    spacing: 6

                                                    Button {
                                                        visible: modelData.musicbrainzUrl !== ""
                                                        text: qsTr("MusicBrainz ↗")
                                                        Material.roundedScale: theme.radius
                                                        focusPolicy: Qt.NoFocus
                                                        onClicked: Qt.openUrlExternally(modelData.musicbrainzUrl)
                                                    }

                                                    Button {
                                                        id: candSelectBtn
                                                        text: qsTr("Select")
                                                        highlighted: isFocused
                                                        enabled: !backend.busy
                                                        Material.roundedScale: theme.radius
                                                        focusPolicy: Qt.NoFocus
                                                        onClicked: backend.chooseCandidate(modelData.releaseMbid)
                                                        contentItem: Label {
                                                            text: candSelectBtn.text
                                                            font: candSelectBtn.font
                                                            color: candSelectBtn.highlighted ? theme.accentForeground : theme.foreground
                                                            horizontalAlignment: Text.AlignHCenter
                                                            verticalAlignment: Text.AlignVCenter
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                // Before / After Preview (hidden while picking from ambiguous candidates)
                                Rectangle {
                                    Layout.fillWidth: true
                                    Layout.fillHeight: true
                                    visible: !(backend.identifyDecision === "ambiguous" && backend.candidates.length > 0)
                                    radius: Math.max(4, theme.radius)
                                    color: win.surfaceBg
                                    border.color: win.borderCol
                                    border.width: 1

                                    ColumnLayout {
                                        anchors.fill: parent
                                        spacing: 0

                                        Label {
                                            Layout.fillWidth: true
                                            padding: 12
                                            text: qsTr("Before / After Preview")
                                            font.pixelSize: 12
                                            font.bold: true
                                            color: win.mutedCol
                                        }
                                        Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: win.borderCol; opacity: 0.6 }

                                        Item {
                                            Layout.fillWidth: true
                                            Layout.fillHeight: true

                                            ListView {
                                                id: previewList
                                                objectName: "previewList"
                                                anchors.fill: parent
                                                clip: true
                                                model: backend.tagPreview
                                                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                                                delegate: Rectangle {
                                                    required property var modelData
                                                    width: ListView.view.width
                                                    height: 54
                                                    color: "transparent"

                                                    ColumnLayout {
                                                        anchors.fill: parent
                                                        anchors.leftMargin: 16
                                                        anchors.rightMargin: 16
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
                                                            color: win.mutedCol
                                                            elide: Text.ElideRight
                                                        }
                                                    }
                                                    Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: win.borderCol; opacity: 0.25 }
                                                }
                                            }

                                            Label {
                                                anchors.centerIn: parent
                                                width: parent.width - 48
                                                horizontalAlignment: Text.AlignHCenter
                                                wrapMode: Text.Wrap
                                                visible: previewList.count === 0 && !backend.identifyActive
                                                text: {
                                                    if (backend.identifyDecision === "selected")
                                                        return qsTr("No matching tracks found for this release.");
                                                    if (backend.identifyDecision !== "" || backend.identifyWarnings.length > 0)
                                                        return qsTr("Identification finished with warnings — adjust Settings or try again.");
                                                    return qsTr("Press I to identify the collection");
                                                }
                                                color: win.mutedCol
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // --------------------------------------------------------
                    // Page 2: Discs (Audio CD ~80 min OR USB Pendrive)
                    // --------------------------------------------------------
                    Item {
                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: 24
                            spacing: 14

                            // Audio CD mode
                            RowLayout {
                                visible: backend.targetMedia === "cd"
                                Layout.fillWidth: true
                                spacing: 10

                                Label {
                                    Layout.fillWidth: true
                                    text: backend.splitMode === "sequential"
                                          ? qsTr("Split mode: Sequential")
                                          : qsTr("Split mode: Fill Gaps")
                                    font.pixelSize: 13
                                    color: win.mutedCol
                                }

                                Button {
                                    objectName: "expandAllDiscsButton"
                                    visible: backend.discs.length > 0
                                    text: backend.allDiscsExpanded ? qsTr("Collapse All") : qsTr("Expand All")
                                    Material.roundedScale: theme.radius
                                    focusPolicy: Qt.NoFocus
                                    onClicked: backend.setAllDiscsExpanded(!backend.allDiscsExpanded)
                                }
                            }

                            Rectangle {
                                visible: backend.targetMedia === "cd"
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                radius: Math.max(4, theme.radius)
                                color: win.surfaceBg
                                border.color: win.borderCol
                                border.width: 1

                                ListView {
                                    id: discList
                                    objectName: "discList"
                                    anchors.fill: parent
                                    anchors.margins: 12
                                    clip: true
                                    model: backend.discs
                                    spacing: 10
                                    delegate: Rectangle {
                                        id: discCard
                                        required property var modelData
                                        readonly property bool isExpanded: Boolean(modelData.expanded)
                                        width: ListView.view.width
                                        height: discCol.implicitHeight
                                        radius: Math.max(4, theme.radius)
                                        color: theme.background
                                        border.color: win.borderCol
                                        border.width: 1

                                        ColumnLayout {
                                            id: discCol
                                            width: parent.width
                                            spacing: 0

                                            // Clickable disc header (expand / collapse)
                                            Rectangle {
                                                Layout.fillWidth: true
                                                Layout.preferredHeight: 52
                                                radius: Math.max(4, theme.radius)
                                                color: discHeaderHover.hovered ? theme.colors.selection : "transparent"

                                                RowLayout {
                                                    anchors.fill: parent
                                                    anchors.leftMargin: 16
                                                    anchors.rightMargin: 16
                                                    spacing: 12

                                                    Label {
                                                        text: discCard.isExpanded ? "▾" : "▸"
                                                        font.pixelSize: 14
                                                        color: theme.accent
                                                    }
                                                    Label {
                                                        text: qsTr("CD %1").arg(discCard.modelData.id)
                                                        font.bold: true
                                                        color: theme.accent
                                                    }
                                                    Label {
                                                        Layout.fillWidth: true
                                                        text: qsTr("%Ln tracks", "", discCard.modelData.trackCount)
                                                    }
                                                    Label {
                                                        text: discCard.modelData.totalFormatted + (discCard.modelData.overflow ? " [OVERFLOW]" : (discCard.modelData.nearLimit ? " [NEAR LIMIT]" : " [OK]"))
                                                        font.bold: true
                                                        color: discCard.modelData.overflow
                                                               ? (theme.colors.red || theme.accent)
                                                               : (discCard.modelData.nearLimit ? (theme.colors.yellow || theme.accent) : (theme.colors.green || theme.foreground))
                                                    }
                                                }

                                                HoverHandler { id: discHeaderHover }
                                                MouseArea {
                                                    anchors.fill: parent
                                                    cursorShape: Qt.PointingHandCursor
                                                    onClicked: backend.toggleDiscExpanded(discCard.modelData.id)
                                                }
                                            }

                                            // Track listing inside this disc
                                            Rectangle {
                                                visible: discCard.isExpanded && discCard.modelData.tracks.length > 0
                                                Layout.fillWidth: true
                                                Layout.preferredHeight: 1
                                                color: win.borderCol
                                                opacity: 0.5
                                            }

                                            ColumnLayout {
                                                visible: discCard.isExpanded
                                                Layout.fillWidth: true
                                                spacing: 0

                                                Repeater {
                                                    model: discCard.isExpanded ? discCard.modelData.tracks : []
                                                    delegate: Rectangle {
                                                        required property var modelData
                                                        Layout.fillWidth: true
                                                        Layout.preferredHeight: 34
                                                        color: "transparent"

                                                        RowLayout {
                                                            anchors.fill: parent
                                                            anchors.leftMargin: 32
                                                            anchors.rightMargin: 16
                                                            spacing: 12

                                                            Label {
                                                                Layout.preferredWidth: 28
                                                                text: modelData.num + "."
                                                                font.pixelSize: 12
                                                                color: win.mutedCol
                                                            }
                                                            Label {
                                                                Layout.fillWidth: true
                                                                text: modelData.artist !== "" ? (modelData.artist + " — " + modelData.title) : modelData.title
                                                                font.pixelSize: 12
                                                                elide: Text.ElideRight
                                                            }
                                                            Label {
                                                                Layout.preferredWidth: 48
                                                                horizontalAlignment: Text.AlignRight
                                                                text: modelData.duration
                                                                font.pixelSize: 12
                                                                color: win.mutedCol
                                                            }
                                                        }

                                                        Rectangle {
                                                            anchors.bottom: parent.bottom
                                                            width: parent.width
                                                            height: 1
                                                            color: win.borderCol
                                                            opacity: 0.18
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                Label {
                                    anchors.centerIn: parent
                                    visible: discList.count === 0
                                    text: qsTr("No discs planned yet")
                                    color: win.mutedCol
                                }
                            }

                            // USB Pendrive mode
                            RowLayout {
                                visible: backend.targetMedia === "usb"
                                Layout.fillWidth: true
                                spacing: 10

                                TextField {
                                    id: usbDestField
                                    objectName: "usbDestField"
                                    Layout.fillWidth: true
                                    text: backend.usbDest
                                    placeholderText: qsTr("USB pendrive mount path (e.g. /run/media/...)")
                                }

                                Button {
                                    objectName: "browseUsbButton"
                                    text: qsTr("Browse")
                                    Material.roundedScale: theme.radius
                                    focusPolicy: Qt.NoFocus
                                    onClicked: backend.pickUsbFolder()
                                }

                                Button {
                                    objectName: "usbCapacityButton"
                                    text: qsTr("Capacity: %1").arg(backend.usbCapacity)
                                    Material.roundedScale: theme.radius
                                    focusPolicy: Qt.NoFocus
                                    onClicked: backend.cycleUsbCapacity()
                                }

                                Button {
                                    objectName: "usbLayoutButton"
                                    text: backend.usbLayout === "flat" ? qsTr("Layout: Flat") : qsTr("Layout: By Album")
                                    Material.roundedScale: theme.radius
                                    focusPolicy: Qt.NoFocus
                                    onClicked: backend.toggleUsbLayout()
                                }

                                Button {
                                    id: exportUsbButton
                                    objectName: "exportUsbButton"
                                    text: qsTr("Export to USB")
                                    highlighted: true
                                    enabled: backend.usbEntries.length > 0 && backend.usbFits && usbDestField.text.trim() !== "" && !backend.busy
                                    Material.roundedScale: theme.radius
                                    focusPolicy: Qt.NoFocus
                                    onClicked: backend.exportUsb(usbDestField.text)
                                    contentItem: Label {
                                        text: exportUsbButton.text
                                        font: exportUsbButton.font
                                        color: exportUsbButton.enabled ? theme.accentForeground : win.mutedCol
                                        horizontalAlignment: Text.AlignHCenter
                                        verticalAlignment: Text.AlignVCenter
                                    }
                                }
                            }

                            Label {
                                visible: backend.targetMedia === "usb" && backend.usbEntries.length > 0
                                text: qsTr("Total: %1 MB").arg(backend.usbTotalMb.toFixed(1))
                                      + (backend.usbFits ? " [OK]" : " [EXCEEDS]")
                                font.pixelSize: 12
                                font.bold: true
                                color: backend.usbFits ? (theme.colors.green || theme.foreground) : (theme.colors.red || theme.accent)
                            }

                            Rectangle {
                                visible: backend.targetMedia === "usb"
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                radius: Math.max(4, theme.radius)
                                color: win.surfaceBg
                                border.color: win.borderCol
                                border.width: 1

                                ListView {
                                    id: usbList
                                    objectName: "usbList"
                                    anchors.fill: parent
                                    clip: true
                                    model: backend.usbEntries
                                    delegate: Rectangle {
                                        required property var modelData
                                        width: ListView.view.width
                                        height: 40
                                        color: "transparent"

                                        RowLayout {
                                            anchors.fill: parent
                                            anchors.leftMargin: 16
                                            anchors.rightMargin: 16
                                            spacing: 12

                                            Label {
                                                Layout.fillWidth: true
                                                text: modelData.dest
                                                elide: Text.ElideRight
                                            }
                                            Label {
                                                text: modelData.sizeMb
                                                color: win.mutedCol
                                                font.pixelSize: 12
                                            }
                                        }
                                        Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: win.borderCol; opacity: 0.25 }
                                    }
                                }

                                Label {
                                    anchors.centerIn: parent
                                    visible: usbList.count === 0
                                    text: qsTr("Open an audio folder to organize for USB pendrive")
                                    color: win.mutedCol
                                }
                            }
                        }
                    }

                    // --------------------------------------------------------
                    // Page 3: Download (Probe first -> Select All/None -> Overall & Per-track progress)
                    // --------------------------------------------------------
                    Item {
                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: 24
                            spacing: 14

                            // Step 1: URL + Load Playlist
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 10

                                TextField {
                                    id: downloadUrlField
                                    objectName: "downloadUrlField"
                                    Layout.fillWidth: true
                                    placeholderText: qsTr("Audio or playlist URL (https://...)")
                                    enabled: !backend.downloadActive
                                    onAccepted: backend.probeDownload(text, downloadDestField.text)
                                }

                                Button {
                                    id: probeButton
                                    objectName: "probeButton"
                                    text: qsTr("Load Playlist")
                                    highlighted: backend.downloadItems.length === 0
                                    enabled: downloadUrlField.text.trim() !== "" && !backend.busy && !backend.downloadActive
                                    Material.roundedScale: theme.radius
                                    focusPolicy: Qt.NoFocus
                                    onClicked: backend.probeDownload(downloadUrlField.text, downloadDestField.text)
                                    contentItem: Label {
                                        text: probeButton.text
                                        font: probeButton.font
                                        color: probeButton.enabled ? (probeButton.highlighted ? theme.accentForeground : theme.foreground) : win.mutedCol
                                        horizontalAlignment: Text.AlignHCenter
                                        verticalAlignment: Text.AlignVCenter
                                    }
                                }
                            }

                            // Step 2: Destination + Format + Select All/None + Download Selected
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 10

                                TextField {
                                    id: downloadDestField
                                    objectName: "downloadDestField"
                                    Layout.fillWidth: true
                                    text: backend.downloadDest
                                    placeholderText: qsTr("Download folder")
                                    enabled: !backend.downloadActive
                                }

                                Button {
                                    objectName: "browseDownloadButton"
                                    text: qsTr("Browse")
                                    enabled: !backend.downloadActive
                                    Material.roundedScale: theme.radius
                                    focusPolicy: Qt.NoFocus
                                    onClicked: backend.pickDownloadFolder()
                                }

                                Button {
                                    objectName: "formatButton"
                                    text: qsTr("Format: %1").arg(backend.downloadFormat)
                                    enabled: !backend.downloadActive
                                    Material.roundedScale: theme.radius
                                    focusPolicy: Qt.NoFocus
                                    onClicked: backend.cycleDownloadFormat()
                                }

                                CheckBox {
                                    objectName: "playlistSubfolderCheck"
                                    text: qsTr("Playlist subfolder")
                                    checked: backend.createPlaylistSubfolder
                                    enabled: !backend.downloadActive
                                    focusPolicy: Qt.NoFocus
                                    onToggled: backend.togglePlaylistSubfolder()
                                }

                                CheckBox {
                                    objectName: "forceRedownloadCheck"
                                    text: qsTr("Re-download anyway")
                                    checked: backend.forceRedownload
                                    enabled: !backend.downloadActive
                                    focusPolicy: Qt.NoFocus
                                    onToggled: backend.toggleForceRedownload()
                                }

                                Button {
                                    objectName: "selectAllButton"
                                    text: backend.allDownloadItemsSelected ? qsTr("Deselect All") : qsTr("Select All")
                                    enabled: backend.downloadItems.length > 0 && !backend.downloadActive
                                    Material.roundedScale: theme.radius
                                    focusPolicy: Qt.NoFocus
                                    onClicked: backend.selectAllDownloadItems(!backend.allDownloadItemsSelected)
                                }

                                Button {
                                    id: downloadStartButton
                                    objectName: "downloadStartButton"
                                    visible: !backend.downloadActive
                                    text: qsTr("Download Selected")
                                    highlighted: true
                                    enabled: backend.canStartDownload && downloadUrlField.text.trim() !== ""
                                    Material.roundedScale: theme.radius
                                    focusPolicy: Qt.NoFocus
                                    onClicked: backend.startDownload(downloadUrlField.text, downloadDestField.text)
                                    contentItem: Label {
                                        text: downloadStartButton.text
                                        font: downloadStartButton.font
                                        color: downloadStartButton.enabled ? theme.accentForeground : win.mutedCol
                                        horizontalAlignment: Text.AlignHCenter
                                        verticalAlignment: Text.AlignVCenter
                                    }
                                }

                                Button {
                                    objectName: "cancelDownloadButton"
                                    visible: backend.downloadActive
                                    text: qsTr("Cancel")
                                    Material.roundedScale: theme.radius
                                    focusPolicy: Qt.NoFocus
                                    onClicked: backend.cancelDownload()
                                }
                            }

                            Label {
                                Layout.fillWidth: true
                                visible: backend.downloadError !== ""
                                text: backend.downloadError
                                color: theme.colors.red || theme.accent
                                wrapMode: Text.Wrap
                            }

                            // Overall playlist progress card
                            Rectangle {
                                Layout.fillWidth: true
                                Layout.preferredHeight: 58
                                visible: backend.downloadItems.length > 0 || backend.downloadActive
                                radius: Math.max(4, theme.radius)
                                color: win.surfaceBg
                                border.color: win.borderCol
                                border.width: 1

                                ColumnLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 14
                                    anchors.rightMargin: 14
                                    anchors.topMargin: 8
                                    anchors.bottomMargin: 8
                                    spacing: 6

                                    RowLayout {
                                        Layout.fillWidth: true
                                        Label {
                                            Layout.fillWidth: true
                                            font.pixelSize: 12
                                            font.bold: true
                                            text: backend.downloadActive
                                                  ? qsTr("Overall progress: %1/%2 tracks · %3%")
                                                        .arg(backend.downloadCurrentItem)
                                                        .arg(backend.downloadTotalItems)
                                                        .arg(Math.round(backend.downloadOverallPercent))
                                                  : (backend.downloadDoneDir !== ""
                                                     ? qsTr("Playlist download complete (100%)")
                                                     : qsTr("%1 of %2 tracks selected")
                                                           .arg(backend.downloadSelectedCount)
                                                           .arg(backend.downloadItems.length))
                                        }
                                        Label {
                                            font.pixelSize: 11
                                            color: win.mutedCol
                                            text: (backend.downloadSpeed !== "" ? backend.downloadSpeed : "")
                                                  + (backend.downloadEta !== "" ? " · ETA " + backend.downloadEta : "")
                                        }
                                    }

                                    ProgressBar {
                                        objectName: "overallProgressBar"
                                        Layout.fillWidth: true
                                        from: 0
                                        to: 100
                                        value: backend.downloadOverallPercent
                                    }
                                }
                            }

                            // Per-track list with checkbox + individual progress bar & status
                            Rectangle {
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                radius: Math.max(4, theme.radius)
                                color: win.surfaceBg
                                border.color: win.borderCol
                                border.width: 1

                                ListView {
                                    id: downloadList
                                    objectName: "downloadList"
                                    anchors.fill: parent
                                    clip: true
                                    model: backend.downloadItems
                                    delegate: Rectangle {
                                        required property var modelData
                                        width: ListView.view.width
                                        height: 48
                                        color: dlHover.hovered ? theme.colors.selection : "transparent"

                                        RowLayout {
                                            anchors.fill: parent
                                            anchors.leftMargin: 10
                                            anchors.rightMargin: 14
                                            spacing: 10

                                            CheckBox {
                                                checked: modelData.selected
                                                enabled: !backend.downloadActive
                                                focusPolicy: Qt.NoFocus
                                                onToggled: backend.toggleDownloadItem(modelData.index)
                                            }

                                            Label {
                                                Layout.preferredWidth: 28
                                                text: modelData.index + "."
                                                color: win.mutedCol
                                                font.pixelSize: 12
                                            }

                                            Label {
                                                Layout.fillWidth: true
                                                text: modelData.title
                                                elide: Text.ElideRight
                                            }

                                            Label {
                                                Layout.preferredWidth: 48
                                                horizontalAlignment: Text.AlignRight
                                                text: modelData.duration
                                                color: win.mutedCol
                                                font.pixelSize: 12
                                            }

                                            ProgressBar {
                                                Layout.preferredWidth: 110
                                                from: 0
                                                to: 100
                                                value: modelData.progress
                                            }

                                            Label {
                                                Layout.preferredWidth: 68
                                                horizontalAlignment: Text.AlignRight
                                                font.pixelSize: 11
                                                font.bold: true
                                                text: modelData.statusLabel
                                                color: modelData.status === "completed"
                                                       ? (theme.colors.green || theme.accent)
                                                       : modelData.status === "error"
                                                         ? (theme.colors.red || theme.accent)
                                                         : modelData.status === "skipped"
                                                           ? (theme.colors.yellow || theme.accent)
                                                           : modelData.status === "downloading"
                                                             ? theme.accent
                                                             : win.mutedCol
                                            }
                                        }

                                        Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: win.borderCol; opacity: 0.25 }
                                        HoverHandler { id: dlHover }
                                    }
                                }

                                Label {
                                    anchors.centerIn: parent
                                    visible: downloadList.count === 0
                                    text: qsTr("Paste a URL and click Load Playlist to inspect tracks before downloading")
                                    color: win.mutedCol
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

                    // --------------------------------------------------------
                    // Page 4: Settings (all preferences editable in UI)
                    // --------------------------------------------------------
                    Item {
                        Flickable {
                            anchors.fill: parent
                            anchors.margins: 24
                            clip: true
                            contentWidth: width
                            contentHeight: settingsCol.implicitHeight + 24

                            ColumnLayout {
                                id: settingsCol
                                width: parent.width
                                spacing: 18

                                Label {
                                    objectName: "configFeedbackLabel"
                                    visible: backend.configFeedback !== ""
                                    text: backend.configFeedback
                                    font.bold: true
                                    color: backend.configFeedback === "Saved" ? (theme.colors.green || theme.accent) : (theme.colors.red || theme.accent)
                                }

                                // 1. General / Folders
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: genCol.implicitHeight + 28
                                    radius: Math.max(4, theme.radius)
                                    color: win.surfaceBg
                                    border.color: win.borderCol
                                    border.width: 1

                                    ColumnLayout {
                                        id: genCol
                                        anchors.fill: parent
                                        anchors.margins: 14
                                        spacing: 10

                                        Label { text: qsTr("General & Folders"); font.bold: true; color: theme.accent }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 10
                                            TextField {
                                                id: cfgSourceField
                                                objectName: "cfgSourceField"
                                                Layout.fillWidth: true
                                                text: backend.configSourcePath
                                                placeholderText: qsTr("Default collection folder")
                                            }
                                            Button {
                                                text: qsTr("Browse")
                                                Material.roundedScale: theme.radius
                                                focusPolicy: Qt.NoFocus
                                                onClicked: backend.pickConfigSourceFolder()
                                            }
                                        }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 10
                                            TextField {
                                                id: cfgDownloadField
                                                objectName: "cfgDownloadField"
                                                Layout.fillWidth: true
                                                text: backend.downloadDest
                                                placeholderText: qsTr("Default download folder")
                                            }
                                            Button {
                                                text: qsTr("Browse")
                                                Material.roundedScale: theme.radius
                                                focusPolicy: Qt.NoFocus
                                                onClicked: backend.pickDownloadFolder()
                                            }
                                        }
                                    }
                                }

                                // 2. Metadata (AcoustID + fpcalc)
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: metaCol.implicitHeight + 28
                                    radius: Math.max(4, theme.radius)
                                    color: win.surfaceBg
                                    border.color: win.borderCol
                                    border.width: 1

                                    ColumnLayout {
                                        id: metaCol
                                        anchors.fill: parent
                                        anchors.margins: 14
                                        spacing: 10

                                        Label { text: qsTr("Metadata & Fingerprinting"); font.bold: true; color: theme.accent }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 10
                                            TextField {
                                                id: cfgApiKeyField
                                                objectName: "cfgApiKeyField"
                                                Layout.fillWidth: true
                                                text: backend.configAcoustIdKey
                                                echoMode: win.showApiKey ? TextInput.Normal : TextInput.Password
                                                placeholderText: qsTr("AcoustID API key (free at acoustid.org/new-application)")
                                            }
                                            Button {
                                                objectName: "toggleApiKeyButton"
                                                text: win.showApiKey ? qsTr("Hide") : qsTr("Show")
                                                Material.roundedScale: theme.radius
                                                focusPolicy: Qt.NoFocus
                                                onClicked: win.showApiKey = !win.showApiKey
                                            }
                                        }

                                        Label {
                                            Layout.fillWidth: true
                                            font.pixelSize: 11
                                            color: backend.hasFpcalc ? (theme.colors.green || win.mutedCol) : (theme.colors.yellow || win.mutedCol)
                                            text: backend.hasFpcalc
                                                  ? qsTr("fpcalc [OK] — audio fingerprinting ready")
                                                  : qsTr("fpcalc [--] — install with: sudo pacman -S chromaprint")
                                            wrapMode: Text.Wrap
                                        }
                                    }
                                }

                                // 3. Download (yt-dlp)
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: dlCfgCol.implicitHeight + 28
                                    radius: Math.max(4, theme.radius)
                                    color: win.surfaceBg
                                    border.color: win.borderCol
                                    border.width: 1

                                    ColumnLayout {
                                        id: dlCfgCol
                                        anchors.fill: parent
                                        anchors.margins: 14
                                        spacing: 10

                                        Label { text: qsTr("Download (yt-dlp)"); font.bold: true; color: theme.accent }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 12

                                            Label { text: qsTr("Default format:"); color: win.mutedCol }
                                            ComboBox {
                                                id: cfgFormatCombo
                                                model: ["mp3", "flac", "opus", "m4a", "wav"]
                                                currentIndex: Math.max(0, model.indexOf(backend.downloadFormat))
                                            }

                                            Label { text: qsTr("Quality:"); color: win.mutedCol }
                                            ComboBox {
                                                id: cfgQualityCombo
                                                model: ["best", "320k", "256k", "192k", "128k"]
                                                currentIndex: Math.max(0, model.indexOf(backend.configDownloadQuality))
                                            }

                                            Item { Layout.fillWidth: true }
                                        }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 16
                                            CheckBox {
                                                id: cfgSubfolderCheck
                                                text: qsTr("Playlist subfolder")
                                                checked: backend.createPlaylistSubfolder
                                            }
                                            CheckBox {
                                                id: cfgSkipExistingCheck
                                                text: qsTr("Skip already downloaded")
                                                checked: backend.configSkipExisting
                                            }
                                        }

                                        TextField {
                                            id: cfgCookiesField
                                            Layout.fillWidth: true
                                            text: backend.configCookiesBrowser
                                            placeholderText: qsTr("Browser cookies (optional, e.g. firefox, chromium — empty to disable)")
                                        }
                                    }
                                }

                                // 4. Burning / CD
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: burnCfgCol.implicitHeight + 28
                                    radius: Math.max(4, theme.radius)
                                    color: win.surfaceBg
                                    border.color: win.borderCol
                                    border.width: 1

                                    ColumnLayout {
                                        id: burnCfgCol
                                        anchors.fill: parent
                                        anchors.margins: 14
                                        spacing: 10

                                        Label { text: qsTr("Burning & Discs"); font.bold: true; color: theme.accent }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 12

                                            TextField {
                                                id: cfgDeviceField
                                                Layout.fillWidth: true
                                                text: backend.configBurnDevice
                                                placeholderText: qsTr("Optical drive device (e.g. /dev/sr0)")
                                            }

                                            Label { text: qsTr("Speed:"); color: win.mutedCol }
                                            ComboBox {
                                                id: cfgSpeedCombo
                                                model: ["1", "2", "4", "8", "12", "16", "24", "32", "48"]
                                                currentIndex: Math.max(0, model.indexOf(String(backend.configBurnSpeed)))
                                            }

                                            Label { text: qsTr("Split mode:"); color: win.mutedCol }
                                            ComboBox {
                                                id: cfgSplitCombo
                                                model: [qsTr("Sequential"), qsTr("Fill Gaps")]
                                                currentIndex: backend.splitMode === "fill-gaps" ? 1 : 0
                                            }
                                        }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 16
                                            CheckBox { id: cfgEjectCheck; text: qsTr("Eject after burn"); checked: backend.configBurnEject }
                                            CheckBox { id: cfgNormCheck; text: qsTr("Normalize audio"); checked: backend.configNormalizeAudio }
                                            CheckBox { id: cfgCdTextCheck; text: qsTr("Write CD-Text"); checked: backend.configCdText }
                                            CheckBox { id: cfgVerifyCheck; text: qsTr("Verify after burn"); checked: backend.configVerifyAfterBurn }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: win.borderCol; opacity: 0.6 }

                // Compact status footer
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 32
                    color: win.sidebarBg

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 16
                        anchors.rightMargin: 16
                        spacing: 12

                        Label {
                            objectName: "statusLabel"
                            Layout.fillWidth: true
                            text: backend.statusMessage !== "" ? backend.statusMessage : qsTr("Ready")
                            color: win.mutedCol
                            font.pixelSize: 12
                            elide: Text.ElideRight
                        }

                        Label {
                            text: qsTr("? Shortcuts")
                            color: win.mutedCol
                            font.pixelSize: 11
                        }
                    }
                }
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
            border.color: win.borderCol
            radius: theme.radius
        }

        ColumnLayout {
            spacing: 8
            LayoutMirroring.enabled: win.rightToLeft
            LayoutMirroring.childrenInherit: true

            Repeater {
                model: [
                    { keys: "1 / 2 / 3 / 4 / 5", action: qsTr("Switch between Collection, Tagging, Discs, Download, and Settings") },
                    { keys: "O", action: qsTr("Open audio folder") },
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
                        Layout.preferredWidth: 96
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
