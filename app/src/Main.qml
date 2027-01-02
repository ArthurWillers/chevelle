import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Effects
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
    property int taggingTab: 0
    property bool showApiKey: false
    property bool showAiApiKey: false
    readonly property bool typing: downloadUrlField.activeFocus || downloadDestField.activeFocus || usbDestField.activeFocus || usbFormatLabelField.activeFocus || formatUsbPopup.opened || cfgSourceField.activeFocus || cfgDownloadField.activeFocus || cfgApiKeyField.activeFocus || cfgCookiesField.activeFocus || cfgDeviceField.activeFocus || cfgAiBaseUrlField.activeFocus || cfgAiApiKeyField.activeFocus || trackFixSearchField.activeFocus || fixTitleField.activeFocus || fixArtistField.activeFocus || fixAlbumField.activeFocus || fixYearField.activeFocus || fixTrackNumField.activeFocus || fixFilenameField.activeFocus || trackFixPopup.opened

    function openFixFor(path, suggestedQuery) {
        backend.openTrackFix(path);
        trackFixSearchField.text = suggestedQuery !== undefined && suggestedQuery !== ""
                                   ? suggestedQuery
                                   : (backend.activeFixArtist !== "" ? (backend.activeFixArtist + " " + backend.activeFixTitle) : backend.activeFixTitle);
        fixTitleField.text = backend.activeFixTitle;
        fixArtistField.text = backend.activeFixArtist;
        fixAlbumField.text = backend.activeFixAlbum;
        fixYearField.text = backend.activeFixYear;
        fixTrackNumField.text = backend.activeFixTrackNum;
        fixFilenameField.text = backend.activeFixFilename;
        trackFixPopup.open();
    }
    readonly property var selectedAiProvider: {
        var list = backend.discoveredAiProviders;
        if (!list || list.length === 0)
            return null;
        var idx = cfgAiProviderCombo ? cfgAiProviderCombo.currentIndex : -1;
        if (idx >= 0 && idx < list.length)
            return list[idx];
        for (var i = 0; i < list.length; ++i) {
            if (list[i].id === backend.configAiProvider)
                return list[i];
        }
        return list[0];
    }
    readonly property color sidebarBg: theme.colors.dark_background || theme.background
    readonly property color surfaceBg: theme.colors.lighter_background || theme.background
    readonly property color borderCol: theme.colors.selection || theme.colors.muted || theme.foreground
    readonly property color mutedCol: theme.colors.dark_foreground || theme.colors.muted || theme.foreground
    readonly property color hoverTint: Qt.tint(surfaceBg, Qt.alpha(theme.accent, 0.12))
    readonly property color activeTint: Qt.tint(surfaceBg, Qt.alpha(theme.accent, 0.18))
    readonly property int headerHeight: 68

    component BulkIcon: Item {
        id: bIcon
        property string name: ""
        property color iconColor: theme.foreground
        property int size: 18
        implicitWidth: size
        implicitHeight: size

        Image {
            id: rawIcon
            anchors.fill: parent
            source: bIcon.name !== "" ? ("qrc:/icons/" + bIcon.name + ".svg") : ""
            sourceSize: Qt.size(bIcon.size * 2, bIcon.size * 2)
            fillMode: Image.PreserveAspectFit
            visible: false
        }

        MultiEffect {
            anchors.fill: rawIcon
            source: rawIcon
            colorization: 1.0
            colorizationColor: bIcon.iconColor
            visible: bIcon.name !== ""
        }
    }

    component ActionButton: Button {
        id: btn
        property string iconName: ""
        hoverEnabled: true
        focusPolicy: Qt.NoFocus
        leftInset: 0
        rightInset: 0
        topInset: 0
        bottomInset: 0
        leftPadding: 14
        rightPadding: 14
        topPadding: 5
        bottomPadding: 5
        implicitHeight: 34

        HoverHandler {
            cursorShape: btn.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
        }

        background: Rectangle {
            radius: Math.max(4, theme.radius)
            color: {
                if (!btn.enabled)
                    return Qt.alpha(win.surfaceBg, 0.55)
                if (btn.highlighted) {
                    if (btn.down)
                        return Qt.darker(theme.accent, 1.18)
                    if (btn.hovered)
                        return theme.light ? Qt.darker(theme.accent, 1.10) : Qt.lighter(theme.accent, 1.14)
                    return theme.accent
                }
                if (btn.down)
                    return Qt.tint(win.surfaceBg, Qt.alpha(theme.accent, 0.24))
                if (btn.hovered)
                    return Qt.tint(win.surfaceBg, Qt.alpha(theme.accent, 0.14))
                return win.surfaceBg
            }
            border.width: 1
            border.color: {
                if (!btn.enabled)
                    return Qt.alpha(win.borderCol, 0.45)
                if (btn.highlighted)
                    return btn.hovered
                           ? (theme.light ? Qt.darker(theme.accent, 1.2) : Qt.lighter(theme.accent, 1.25))
                           : theme.accent
                return btn.hovered ? theme.accent : win.borderCol
            }
            Behavior on color { ColorAnimation { duration: 100 } }
            Behavior on border.color { ColorAnimation { duration: 100 } }
        }

        contentItem: RowLayout {
            readonly property color color: !btn.enabled
                                           ? win.mutedCol
                                           : (btn.highlighted ? theme.accentForeground : theme.foreground)
            spacing: 6
            Item { Layout.fillWidth: true }
            BulkIcon {
                visible: btn.iconName !== ""
                name: btn.iconName
                size: 16
                iconColor: parent.color
            }
            Label {
                text: btn.text
                font: btn.font
                color: parent.color
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignVCenter
                elide: Text.ElideRight
            }
            Item { Layout.fillWidth: true }
        }
    }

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
                        Layout.preferredHeight: win.headerHeight

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 14
                            anchors.rightMargin: 14
                            spacing: 12

                            Image {
                                objectName: "sidebarLogoTile"
                                Layout.preferredWidth: 64
                                Layout.preferredHeight: 40
                                Layout.alignment: Qt.AlignVCenter
                                source: "qrc:/chevelle-logo.svg"
                                fillMode: Image.PreserveAspectFit
                                smooth: false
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
                                { idx: 0, key: "1", icon: "collection", label: qsTr("Collection") },
                                { idx: 1, key: "2", icon: "tagging", label: qsTr("Tagging") },
                                { idx: 2, key: "3", icon: "discs", label: qsTr("Discs") },
                                { idx: 3, key: "4", icon: "download", label: qsTr("Download") },
                                { idx: 4, key: "5", icon: "settings", label: qsTr("Settings") }
                            ]
                            delegate: Rectangle {
                                id: navItem
                                required property var modelData
                                readonly property bool active: win.mode === modelData.idx
                                objectName: "nav_" + modelData.idx
                                Layout.fillWidth: true
                                Layout.preferredHeight: 38
                                radius: Math.min(6, Math.max(4, theme.radius))
                                color: active ? win.activeTint : (navHover.hovered ? win.hoverTint : "transparent")
                                border.color: active ? Qt.alpha(theme.accent, 0.45) : (navHover.hovered ? win.borderCol : "transparent")
                                border.width: 1
                                Behavior on color { ColorAnimation { duration: 100 } }
                                Behavior on border.color { ColorAnimation { duration: 100 } }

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

                                    BulkIcon {
                                        name: navItem.modelData.icon
                                        size: 18
                                        iconColor: (navItem.active || navHover.hovered) ? theme.accent : win.mutedCol
                                    }
                                    Label {
                                        Layout.fillWidth: true
                                        text: navItem.modelData.label
                                        font.pixelSize: 13
                                        font.bold: navItem.active
                                        color: (navItem.active || navHover.hovered) ? theme.foreground : win.mutedCol
                                    }
                                    Label {
                                        text: navItem.modelData.key
                                        font.pixelSize: 11
                                        color: (navItem.active || navHover.hovered) ? theme.accent : win.mutedCol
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
                    Layout.preferredHeight: win.headerHeight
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

                        ActionButton {
                            id: openButton
                            objectName: "openButton"
                            iconName: "folder-open"
                            visible: win.mode === 0
                            text: qsTr("Open Folder")
                            highlighted: true
                            onClicked: backend.pickCollectionFolder()
                        }

                        ActionButton {
                            id: useAiButton
                            objectName: "useAiButton"
                            iconName: "ai"
                            visible: win.mode === 1 && backend.canUseAiAssist
                            text: qsTr("Use AI")
                            enabled: !backend.busy
                            onClicked: backend.runAiAssist()
                        }

                        ActionButton {
                            id: verifyAiButton
                            objectName: "verifyAiButton"
                            iconName: "ai"
                            visible: win.mode === 1 && backend.canVerifyWithAi
                            text: qsTr("Verify with AI")
                            enabled: !backend.busy
                            onClicked: backend.verifyMatchesWithAi()
                        }

                        ActionButton {
                            id: identifyPerTrackButton
                            objectName: "identifyPerTrackButton"
                            visible: win.mode === 1
                            text: qsTr("Identify Each Track")
                            enabled: backend.folderPath !== "" && !backend.busy
                            onClicked: backend.identifyPerTrack()
                        }

                        ActionButton {
                            id: identifyButton
                            objectName: "identifyButton"
                            iconName: "tagging"
                            visible: win.mode === 1
                            text: qsTr("Identify")
                            highlighted: true
                            enabled: backend.folderPath !== "" && !backend.busy
                            onClicked: backend.identifyCollection()
                        }

                        ActionButton {
                            objectName: "targetMediaButton"
                            visible: win.mode === 2
                            text: backend.targetMedia === "cd" ? qsTr("Target: Audio CD") : qsTr("Target: USB Pendrive")
                            onClicked: backend.toggleTargetMedia()
                        }

                        ActionButton {
                            objectName: "modeButton"
                            visible: win.mode === 2 && backend.targetMedia === "cd"
                            text: qsTr("Switch Split Mode")
                            onClicked: backend.toggleSplitMode()
                        }

                        ActionButton {
                            id: saveSettingsButton
                            objectName: "saveSettingsButton"
                            visible: win.mode === 4
                            text: qsTr("Save Settings")
                            highlighted: true
                            enabled: !backend.busy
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
                                split_mode: cfgSplitCombo.currentIndex === 1 ? "fill-gaps" : "sequential",
                                ai_enabled: cfgAiEnabledCheck.checked,
                                ai_provider: win.selectedAiProvider ? win.selectedAiProvider.id : backend.configAiProvider,
                                ai_base_url: cfgAiBaseUrlField.text,
                                ai_model: (win.selectedAiProvider && win.selectedAiProvider.models && cfgAiModelCombo.currentIndex >= 0 && cfgAiModelCombo.currentIndex < win.selectedAiProvider.models.length)
                                          ? win.selectedAiProvider.models[cfgAiModelCombo.currentIndex].id
                                          : backend.configAiModel,
                                ai_api_key: cfgAiApiKeyField.text,
                                ai_acp_command: ""
                            })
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
                                                color: rowHover.hovered ? win.hoverTint : "transparent"
                                                Behavior on color { ColorAnimation { duration: 90 } }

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
                                        visible: backend.activeCoverSource !== ""
                                        text: qsTr("Cover source: %1").arg(backend.activeCoverSource)
                                        font.pixelSize: 11
                                        color: win.mutedCol
                                        elide: Text.ElideRight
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

                                    ActionButton {
                                        objectName: "openMusicBrainzButton"
                                        iconName: "external-link"
                                        Layout.fillWidth: true
                                        visible: backend.activeMusicBrainzUrl !== ""
                                        text: qsTr("Open on MusicBrainz")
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

                                    // Compact focused-track Before -> After summary (Picard-style inspector)
                                    Rectangle {
                                        id: focusedTrackCard
                                        objectName: "focusedTrackCard"
                                        Layout.fillWidth: true
                                        readonly property var ft: backend.focusedPreviewTrack
                                        visible: (ft.path || "") !== "" && !(backend.identifyDecision === "ambiguous" && backend.candidates.length > 0)
                                        implicitHeight: ftCol.implicitHeight + 16
                                        radius: Math.max(4, theme.radius)
                                        color: theme.background
                                        border.color: win.borderCol
                                        border.width: 1

                                        ColumnLayout {
                                            id: ftCol
                                            anchors.fill: parent
                                            anchors.margins: 8
                                            spacing: 4

                                            RowLayout {
                                                Layout.fillWidth: true
                                                spacing: 6

                                                Label {
                                                    Layout.fillWidth: true
                                                    text: qsTr("Selected Track")
                                                    font.pixelSize: 10
                                                    font.bold: true
                                                    color: win.mutedCol
                                                }

                                                Rectangle {
                                                    readonly property string badge: focusedTrackCard.ft.sourceBadge || ""
                                                    visible: badge !== ""
                                                    radius: 3
                                                    implicitHeight: 19
                                                    implicitWidth: ftBadgeLbl.implicitWidth + 12
                                                    color: (badge === "AI" || badge === "Manual") ? win.activeTint : win.surfaceBg
                                                    border.color: (badge === "AI" || badge === "Manual") ? theme.accent : win.borderCol
                                                    border.width: 1

                                                    Label {
                                                        id: ftBadgeLbl
                                                        anchors.centerIn: parent
                                                        text: parent.badge
                                                        font.pixelSize: 9
                                                        font.bold: true
                                                        color: (parent.badge === "AI" || parent.badge === "Manual") ? theme.accent : win.mutedCol
                                                    }
                                                }
                                            }

                                            Label {
                                                Layout.fillWidth: true
                                                text: (focusedTrackCard.ft.afterTitle || focusedTrackCard.ft.file || "")
                                                font.pixelSize: 12
                                                font.bold: true
                                                color: theme.foreground
                                                wrapMode: Text.Wrap
                                            }

                                            Label {
                                                Layout.fillWidth: true
                                                text: ((focusedTrackCard.ft.beforeTitle || "") !== "" ? focusedTrackCard.ft.beforeTitle : "-")
                                                      + " -> " + (focusedTrackCard.ft.afterTitle || "")
                                                font.pixelSize: 11
                                                color: win.mutedCol
                                                wrapMode: Text.Wrap
                                            }

                                            Label {
                                                Layout.fillWidth: true
                                                visible: (focusedTrackCard.ft.afterAlbum || "") !== ""
                                                text: (focusedTrackCard.ft.afterAlbum || "")
                                                      + ((focusedTrackCard.ft.afterYear || "") !== "" ? " (" + focusedTrackCard.ft.afterYear + ")" : "")
                                                font.pixelSize: 11
                                                color: win.mutedCol
                                                elide: Text.ElideRight
                                            }

                                            ActionButton {
                                                Layout.fillWidth: true
                                                implicitHeight: 28
                                                topPadding: 4
                                                bottomPadding: 4
                                                text: qsTr("Fix")
                                                onClicked: win.openFixFor(focusedTrackCard.ft.path || "",
                                                                          (focusedTrackCard.ft.afterArtist || "") + " " + (focusedTrackCard.ft.afterTitle || ""))
                                            }
                                        }
                                    }

                                    Item { Layout.fillHeight: true }

                                    CheckBox {
                                        objectName: "renameFilesCheck"
                                        Layout.fillWidth: true
                                        text: qsTr("Rename files (Artist - Title)")
                                        checked: backend.renameFilesOnApply
                                        enabled: !backend.busy
                                        focusPolicy: Qt.NoFocus
                                        onToggled: backend.toggleRenameFilesOnApply()
                                        HoverHandler { cursorShape: parent.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor }
                                    }

                                    ActionButton {
                                        id: applyButton
                                        objectName: "applyButton"
                                        Layout.fillWidth: true
                                        text: backend.tagPreviewSelectedCount > 0
                                              ? qsTr("Apply Tags (%1)").arg(backend.tagPreviewSelectedCount)
                                              : qsTr("Apply Tags")
                                        highlighted: true
                                        enabled: backend.canApplyTags && !backend.busy
                                        onClicked: backend.applyTags()
                                    }

                                    ActionButton {
                                        objectName: "undoButton"
                                        Layout.fillWidth: true
                                        text: qsTr("Undo Last Tagging")
                                        enabled: backend.canUndoTags && !backend.busy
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
                                            indeterminate: backend.identifyTotal <= 0 || backend.applyTagsActive
                                            from: 0
                                            to: Math.max(1, backend.identifyTotal)
                                            value: backend.identifyCurrent
                                        }
                                    }
                                }

                                // Mixed playlist hint when single-album mode leaves >50% unmatched
                                Rectangle {
                                    objectName: "mixedPlaylistBanner"
                                    Layout.fillWidth: true
                                    visible: backend.isMixedPlaylistHint
                                    implicitHeight: mixedRow.implicitHeight + 20
                                    radius: Math.max(4, theme.radius)
                                    color: win.hoverTint
                                    border.color: theme.accent
                                    border.width: 1

                                    RowLayout {
                                        id: mixedRow
                                        anchors.fill: parent
                                        anchors.margins: 10
                                        spacing: 12

                                        Label {
                                            Layout.fillWidth: true
                                            text: qsTr("Most files (%1 unmatched) don't belong to this single album — try per-track identification for mixed playlists.")
                                                  .arg(backend.unmatchedFiles.length)
                                            font.pixelSize: 12
                                            color: theme.foreground
                                            wrapMode: Text.Wrap
                                        }

                                        ActionButton {
                                            objectName: "mixedPlaylistActionButton"
                                            text: qsTr("Identify Each Track (Mixed Playlist)")
                                            highlighted: true
                                            enabled: !backend.busy
                                            onClicked: backend.identifyPerTrack()
                                        }
                                    }
                                }

                                // Visible warnings & decision reason banner (bounded height + scroll + wrap so it never clips or crushes preview)
                                Rectangle {
                                    objectName: "identifyBanner"
                                    Layout.fillWidth: true
                                    visible: backend.identifyWarnings.length > 0 || backend.identifyReason !== ""
                                    implicitHeight: bannerCol.implicitHeight + 20
                                    radius: Math.max(4, theme.radius)
                                    color: win.surfaceBg
                                    border.color: theme.colors.yellow || theme.accent
                                    border.width: 1
                                    clip: true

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

                                        Flickable {
                                            id: warningsFlick
                                            Layout.fillWidth: true
                                            visible: backend.identifyWarnings.length > 0
                                            Layout.preferredHeight: Math.min(warningsCol.implicitHeight, 110)
                                            contentWidth: width
                                            contentHeight: warningsCol.implicitHeight
                                            clip: true
                                            boundsBehavior: Flickable.StopAtBounds
                                            ScrollBar.vertical: ScrollBar { policy: warningsCol.implicitHeight > 110 ? ScrollBar.AlwaysOn : ScrollBar.AsNeeded }

                                            Column {
                                                id: warningsCol
                                                width: warningsFlick.width - 14
                                                spacing: 4

                                                Repeater {
                                                    model: backend.identifyWarnings
                                                    delegate: Label {
                                                        required property string modelData
                                                        width: warningsCol.width
                                                        text: "• " + modelData
                                                        font.pixelSize: 11
                                                        color: win.mutedCol
                                                        wrapMode: Text.Wrap
                                                    }
                                                }
                                            }
                                        }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 8

                                            ActionButton {
                                                objectName: "openSettingsFromTaggingButton"
                                                visible: !backend.hasAcoustIdKey || backend.identifyWarnings.length > 0
                                                text: qsTr("Open Settings")
                                                onClicked: { win.mode = 4; backend.loadConfig() }
                                            }

                                            Item { Layout.fillWidth: true }

                                            ActionButton {
                                                objectName: "dismissWarningsButton"
                                                text: qsTr("Dismiss")
                                                onClicked: backend.dismissIdentifyWarnings()
                                            }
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
                                            color: isFocused
                                                   ? win.activeTint
                                                   : (candMouse.containsMouse ? win.hoverTint : win.surfaceBg)
                                            border.color: isFocused
                                                          ? theme.accent
                                                          : (candMouse.containsMouse ? Qt.alpha(theme.accent, 0.65) : win.borderCol)
                                            border.width: isFocused ? 1.5 : 1
                                            Behavior on color { ColorAnimation { duration: 100 } }
                                            Behavior on border.color { ColorAnimation { duration: 100 } }

                                            MouseArea {
                                                id: candMouse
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

                                                    ActionButton {
                                                        visible: modelData.musicbrainzUrl !== ""
                                                        text: qsTr("MusicBrainz ↗")
                                                        onClicked: Qt.openUrlExternally(modelData.musicbrainzUrl)
                                                    }

                                                    ActionButton {
                                                        id: candSelectBtn
                                                        text: qsTr("Select")
                                                        highlighted: isFocused
                                                        enabled: !backend.busy
                                                        onClicked: backend.chooseCandidate(modelData.releaseMbid)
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

                                        RowLayout {
                                            Layout.fillWidth: true
                                            Layout.preferredHeight: 46
                                            Layout.leftMargin: 12
                                            Layout.rightMargin: 12
                                            spacing: 8

                                            Label {
                                                text: qsTr("Before / After Preview")
                                                font.pixelSize: 12
                                                font.bold: true
                                                color: win.mutedCol
                                            }

                                            ActionButton {
                                                objectName: "matchedTabButton"
                                                Layout.alignment: Qt.AlignVCenter
                                                text: qsTr("Matched (%1)").arg(backend.tagPreview.length)
                                                highlighted: win.taggingTab === 0
                                                implicitHeight: 30
                                                topPadding: 4
                                                bottomPadding: 4
                                                leftPadding: 10
                                                rightPadding: 10
                                                onClicked: win.taggingTab = 0
                                            }

                                            ActionButton {
                                                objectName: "unmatchedTabButton"
                                                Layout.alignment: Qt.AlignVCenter
                                                text: qsTr("Unmatched (%1)").arg(backend.unmatchedTrackRows.length)
                                                highlighted: win.taggingTab === 1
                                                implicitHeight: 30
                                                topPadding: 4
                                                bottomPadding: 4
                                                leftPadding: 10
                                                rightPadding: 10
                                                onClicked: win.taggingTab = 1
                                            }

                                            Item { Layout.fillWidth: true }

                                            ActionButton {
                                                objectName: "selectAllTagPreviewButton"
                                                Layout.alignment: Qt.AlignVCenter
                                                visible: win.taggingTab === 0 && backend.tagPreview.length > 0
                                                text: backend.allTagPreviewSelected ? qsTr("Deselect All") : qsTr("Select All")
                                                implicitHeight: 30
                                                topPadding: 4
                                                bottomPadding: 4
                                                leftPadding: 10
                                                rightPadding: 10
                                                onClicked: backend.selectAllTagPreviewItems(!backend.allTagPreviewSelected)
                                            }
                                        }
                                        Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: win.borderCol; opacity: 0.6 }

                                        // Picard-inspired grouping mode pills
                                        RowLayout {
                                            Layout.fillWidth: true
                                            Layout.preferredHeight: 42
                                            Layout.leftMargin: 12
                                            Layout.rightMargin: 12
                                            visible: win.taggingTab === 0 && backend.tagPreview.length > 0
                                            spacing: 8

                                            ActionButton {
                                                objectName: "groupByAlbumButton"
                                                Layout.alignment: Qt.AlignVCenter
                                                text: qsTr("By Album")
                                                highlighted: backend.previewGroupMode === "album"
                                                implicitHeight: 28
                                                topPadding: 4
                                                bottomPadding: 4
                                                leftPadding: 12
                                                rightPadding: 12
                                                onClicked: backend.setPreviewGroupMode("album")
                                            }

                                            ActionButton {
                                                objectName: "groupByArtistButton"
                                                Layout.alignment: Qt.AlignVCenter
                                                text: qsTr("By Artist")
                                                highlighted: backend.previewGroupMode === "artist"
                                                implicitHeight: 28
                                                topPadding: 4
                                                bottomPadding: 4
                                                leftPadding: 12
                                                rightPadding: 12
                                                onClicked: backend.setPreviewGroupMode("artist")
                                            }

                                            ActionButton {
                                                objectName: "groupFlatButton"
                                                Layout.alignment: Qt.AlignVCenter
                                                text: qsTr("Flat")
                                                highlighted: backend.previewGroupMode === "flat"
                                                implicitHeight: 28
                                                topPadding: 4
                                                bottomPadding: 4
                                                leftPadding: 12
                                                rightPadding: 12
                                                onClicked: backend.setPreviewGroupMode("flat")
                                            }

                                            Item { Layout.fillWidth: true }
                                        }
                                        Rectangle {
                                            Layout.fillWidth: true
                                            Layout.preferredHeight: 1
                                            color: win.borderCol
                                            opacity: 0.45
                                            visible: win.taggingTab === 0 && backend.tagPreview.length > 0
                                        }

                                        Item {
                                            Layout.fillWidth: true
                                            Layout.fillHeight: true

                                            ListView {
                                                id: previewList
                                                objectName: "previewList"
                                                anchors.fill: parent
                                                visible: win.taggingTab === 0
                                                clip: true
                                                model: backend.groupedTagPreview
                                                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                                                delegate: Item {
                                                    id: previewItemRoot
                                                    required property var modelData
                                                    required property int index
                                                    readonly property bool isHeader: Boolean(modelData.isGroupHeader)
                                                    readonly property bool isFocused: !isHeader && backend.focusedPreviewIndex === modelData.index
                                                    width: ListView.view.width
                                                    implicitHeight: isHeader ? 56 : (previewRowLayout.implicitHeight + 14)

                                                    // Group header row (Album or Artist) with checkbox + 38x38 cover thumbnail
                                                    Rectangle {
                                                        visible: previewItemRoot.isHeader
                                                        anchors.fill: parent
                                                        color: grpHover.hovered ? win.hoverTint : theme.background
                                                        Behavior on color { ColorAnimation { duration: 90 } }
                                                        HoverHandler { id: grpHover }

                                                        MouseArea {
                                                            anchors.fill: parent
                                                            cursorShape: Qt.PointingHandCursor
                                                            onClicked: backend.toggleTagPreviewGroup(previewItemRoot.modelData.groupKey || "")
                                                        }

                                                        RowLayout {
                                                            anchors.fill: parent
                                                            anchors.leftMargin: 10
                                                            anchors.rightMargin: 12
                                                            spacing: 10

                                                            CheckBox {
                                                                checked: Boolean(previewItemRoot.modelData.groupAllSelected)
                                                                enabled: !backend.busy
                                                                focusPolicy: Qt.NoFocus
                                                                onToggled: backend.toggleTagPreviewGroup(previewItemRoot.modelData.groupKey || "")
                                                                HoverHandler { cursorShape: parent.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor }
                                                            }

                                                            Rectangle {
                                                                Layout.preferredWidth: 38
                                                                Layout.preferredHeight: 38
                                                                radius: 4
                                                                color: win.surfaceBg
                                                                border.color: win.borderCol
                                                                border.width: 1
                                                                clip: true

                                                                Image {
                                                                    id: grpCoverImg
                                                                    anchors.fill: parent
                                                                    asynchronous: true
                                                                    cache: true
                                                                    fillMode: Image.PreserveAspectCrop
                                                                    source: previewItemRoot.modelData.groupCoverUrl || ""
                                                                    visible: (previewItemRoot.modelData.groupCoverUrl || "") !== "" && status === Image.Ready
                                                                }

                                                                Label {
                                                                    anchors.centerIn: parent
                                                                    visible: !grpCoverImg.visible
                                                                    text: "--"
                                                                    font.family: "monospace"
                                                                    font.pixelSize: 10
                                                                    color: win.mutedCol
                                                                }
                                                            }

                                                            ColumnLayout {
                                                                Layout.fillWidth: true
                                                                spacing: 1

                                                                Label {
                                                                    Layout.fillWidth: true
                                                                    text: previewItemRoot.modelData.groupTitle || ""
                                                                    font.pixelSize: 13
                                                                    font.bold: true
                                                                    color: theme.foreground
                                                                    elide: Text.ElideRight
                                                                }

                                                                Label {
                                                                    Layout.fillWidth: true
                                                                    text: previewItemRoot.modelData.groupSubtitle || ""
                                                                    font.pixelSize: 11
                                                                    color: win.mutedCol
                                                                    elide: Text.ElideRight
                                                                }
                                                            }

                                                            Label {
                                                                text: (previewItemRoot.modelData.groupSelectedCount || 0) + "/" + (previewItemRoot.modelData.groupCount || 0)
                                                                font.family: "monospace"
                                                                font.pixelSize: 11
                                                                font.bold: true
                                                                color: win.mutedCol
                                                            }
                                                        }
                                                        Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: win.borderCol; opacity: 0.65 }
                                                    }

                                                    // Track row (indented when inside Album/Artist group)
                                                    Rectangle {
                                                        visible: !previewItemRoot.isHeader
                                                        anchors.fill: parent
                                                        color: previewItemRoot.isFocused
                                                               ? win.activeTint
                                                               : (pvHover.hovered ? win.hoverTint : "transparent")
                                                        Behavior on color { ColorAnimation { duration: 90 } }

                                                        MouseArea {
                                                            anchors.fill: parent
                                                            cursorShape: Qt.PointingHandCursor
                                                            onClicked: backend.focusTagPreviewItem(previewItemRoot.modelData.index)
                                                        }
                                                        HoverHandler { id: pvHover }

                                                        RowLayout {
                                                            id: previewRowLayout
                                                            anchors.left: parent.left
                                                            anchors.right: parent.right
                                                            anchors.verticalCenter: parent.verticalCenter
                                                            anchors.leftMargin: previewItemRoot.modelData.indented ? 30 : 10
                                                            anchors.rightMargin: 12
                                                            spacing: 8

                                                            CheckBox {
                                                                checked: Boolean(previewItemRoot.modelData.selected)
                                                                enabled: !backend.busy
                                                                focusPolicy: Qt.NoFocus
                                                                onToggled: backend.toggleTagPreviewItem(previewItemRoot.modelData.index)
                                                                HoverHandler { cursorShape: parent.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor }
                                                            }

                                                            Rectangle {
                                                                Layout.preferredWidth: 32
                                                                Layout.preferredHeight: 32
                                                                visible: backend.previewGroupMode !== "album"
                                                                radius: 4
                                                                color: theme.background
                                                                border.color: win.borderCol
                                                                border.width: 1
                                                                clip: true

                                                                Image {
                                                                    id: trkCoverImg
                                                                    anchors.fill: parent
                                                                    asynchronous: true
                                                                    cache: true
                                                                    fillMode: Image.PreserveAspectCrop
                                                                    source: previewItemRoot.modelData.coverUrl || ""
                                                                    visible: (previewItemRoot.modelData.coverUrl || "") !== "" && status === Image.Ready
                                                                }

                                                                Label {
                                                                    anchors.centerIn: parent
                                                                    visible: !trkCoverImg.visible
                                                                    text: "--"
                                                                    font.family: "monospace"
                                                                    font.pixelSize: 9
                                                                    color: win.mutedCol
                                                                }
                                                            }

                                                            ColumnLayout {
                                                                Layout.fillWidth: true
                                                                spacing: 2

                                                                RowLayout {
                                                                    Layout.fillWidth: true
                                                                    spacing: 6

                                                                    Label {
                                                                        Layout.fillWidth: true
                                                                        text: (previewItemRoot.modelData.trackNum || "") + "  " + (previewItemRoot.modelData.file || "")
                                                                              + (previewItemRoot.modelData.matchedBy === "ai_suggestion" ? "  " + qsTr("[AI suggestion — review before applying]") : "")
                                                                        font.bold: true
                                                                        color: previewItemRoot.modelData.matchedBy === "ai_suggestion" ? theme.accent : theme.foreground
                                                                        elide: Text.ElideRight
                                                                    }

                                                                    Rectangle {
                                                                        readonly property string badge: previewItemRoot.modelData.sourceBadge || ""
                                                                        visible: badge !== ""
                                                                        radius: 3
                                                                        implicitHeight: 19
                                                                        implicitWidth: badgeLbl.implicitWidth + 12
                                                                        color: (badge === "AI" || badge === "Manual") ? win.activeTint : theme.background
                                                                        border.color: (badge === "AI" || badge === "Manual") ? theme.accent : win.borderCol
                                                                        border.width: 1

                                                                        Label {
                                                                            id: badgeLbl
                                                                            anchors.centerIn: parent
                                                                            text: parent.badge
                                                                            font.family: "monospace"
                                                                            font.pixelSize: 9
                                                                            font.bold: true
                                                                            color: (parent.badge === "AI" || parent.badge === "Manual") ? theme.accent : win.mutedCol
                                                                        }
                                                                    }
                                                                }

                                                                Label {
                                                                    Layout.fillWidth: true
                                                                    text: ((previewItemRoot.modelData.beforeTitle || "") !== "" ? previewItemRoot.modelData.beforeTitle : "-")
                                                                          + " -> " + (previewItemRoot.modelData.afterTitle || "")
                                                                          + (backend.previewGroupMode !== "album" && (previewItemRoot.modelData.afterAlbum || "") !== ""
                                                                             ? "  [" + previewItemRoot.modelData.afterAlbum + ((previewItemRoot.modelData.afterYear || "") !== "" ? ", " + previewItemRoot.modelData.afterYear : "") + "]"
                                                                             : "")
                                                                    color: win.mutedCol
                                                                    font.pixelSize: 12
                                                                    elide: Text.ElideRight
                                                                }

                                                                Label {
                                                                    Layout.fillWidth: true
                                                                    visible: backend.renameFilesOnApply && (previewItemRoot.modelData.proposedFilename || "") !== "" && previewItemRoot.modelData.proposedFilename !== previewItemRoot.modelData.file
                                                                    text: qsTr("Rename: -> %1").arg(previewItemRoot.modelData.proposedFilename || "")
                                                                    color: theme.accent
                                                                    font.pixelSize: 11
                                                                    elide: Text.ElideRight
                                                                }
                                                            }

                                                            ActionButton {
                                                                text: qsTr("Fix")
                                                                implicitHeight: 30
                                                                leftPadding: 10
                                                                rightPadding: 10
                                                                onClicked: win.openFixFor(previewItemRoot.modelData.path || "",
                                                                                          (previewItemRoot.modelData.afterArtist || "") + " " + (previewItemRoot.modelData.afterTitle || ""))
                                                            }
                                                        }
                                                        Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: win.borderCol; opacity: 0.25 }
                                                    }
                                                }
                                            }

                                            ListView {
                                                id: unmatchedList
                                                objectName: "unmatchedList"
                                                anchors.fill: parent
                                                visible: win.taggingTab === 1
                                                clip: true
                                                model: backend.unmatchedTrackRows
                                                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                                                delegate: Rectangle {
                                                    required property var modelData
                                                    width: ListView.view.width
                                                    height: 48
                                                    color: umHover.hovered ? win.hoverTint : "transparent"
                                                    Behavior on color { ColorAnimation { duration: 90 } }
                                                    HoverHandler { id: umHover }

                                                    RowLayout {
                                                        anchors.fill: parent
                                                        anchors.leftMargin: 16
                                                        anchors.rightMargin: 12
                                                        spacing: 10

                                                        Label {
                                                            Layout.fillWidth: true
                                                            text: modelData.file
                                                            font.bold: true
                                                            elide: Text.ElideRight
                                                        }

                                                        ActionButton {
                                                            text: qsTr("Search / Fix")
                                                            implicitHeight: 30
                                                            leftPadding: 10
                                                            rightPadding: 10
                                                            onClicked: win.openFixFor(modelData.path, modelData.defaultQuery)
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
                                                visible: win.taggingTab === 0 && previewList.count === 0 && !backend.identifyActive
                                                text: {
                                                    if (backend.identifyDecision === "selected")
                                                        return qsTr("No matching tracks found for this release.");
                                                    if (backend.identifyDecision !== "" || backend.identifyWarnings.length > 0)
                                                        return qsTr("Identification finished with warnings — adjust Settings or try again.");
                                                    return qsTr("Press I to identify the collection");
                                                }
                                                color: win.mutedCol
                                            }

                                            Label {
                                                anchors.centerIn: parent
                                                visible: win.taggingTab === 1 && unmatchedList.count === 0
                                                text: qsTr("No unmatched files.")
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

                                ActionButton {
                                    objectName: "expandAllDiscsButton"
                                    visible: backend.discs.length > 0
                                    text: backend.allDiscsExpanded ? qsTr("Collapse All") : qsTr("Expand All")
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
                                        border.color: discHeaderHover.hovered ? Qt.alpha(theme.accent, 0.65) : win.borderCol
                                        border.width: 1
                                        Behavior on border.color { ColorAnimation { duration: 100 } }

                                        ColumnLayout {
                                            id: discCol
                                            width: parent.width
                                            spacing: 0

                                            // Clickable disc header (expand / collapse)
                                            Rectangle {
                                                Layout.fillWidth: true
                                                Layout.preferredHeight: 52
                                                radius: Math.max(4, theme.radius)
                                                color: discHeaderHover.hovered ? win.hoverTint : "transparent"
                                                Behavior on color { ColorAnimation { duration: 100 } }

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

                                ActionButton {
                                    objectName: "browseUsbButton"
                                    text: qsTr("Browse")
                                    onClicked: backend.pickUsbFolder()
                                }

                                ActionButton {
                                    objectName: "usbCapacityButton"
                                    text: qsTr("Capacity: %1").arg(backend.usbCapacity)
                                    onClicked: backend.cycleUsbCapacity()
                                }

                                ActionButton {
                                    objectName: "usbLayoutButton"
                                    text: backend.usbLayout === "by-artist-album"
                                          ? qsTr("Layout: Artist / Album")
                                          : (backend.usbLayout === "flat" ? qsTr("Layout: Flat") : qsTr("Layout: By Album"))
                                    onClicked: backend.toggleUsbLayout()
                                }

                                ActionButton {
                                    objectName: "formatUsbButton"
                                    text: qsTr("Format exFAT…")
                                    enabled: !backend.busy
                                    onClicked: {
                                        formatUsbPopup.selectedDevice = "";
                                        formatUsbPopup.selectedSummary = "";
                                        backend.refreshUsbDevices();
                                        formatUsbPopup.open();
                                    }
                                }

                                ActionButton {
                                    id: exportUsbButton
                                    objectName: "exportUsbButton"
                                    text: qsTr("Export to USB")
                                    highlighted: true
                                    enabled: backend.usbEntries.length > 0 && backend.usbFits && usbDestField.text.trim() !== "" && !backend.busy
                                    onClicked: backend.exportUsb(usbDestField.text)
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
                                                text: modelData.hasCover ? qsTr("Cover OK") : qsTr("No cover")
                                                color: modelData.hasCover ? (theme.colors.green || theme.accent) : win.mutedCol
                                                font.pixelSize: 11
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

                                ActionButton {
                                    id: probeButton
                                    objectName: "probeButton"
                                    text: qsTr("Load Playlist")
                                    highlighted: backend.downloadItems.length === 0
                                    enabled: downloadUrlField.text.trim() !== "" && !backend.busy && !backend.downloadActive
                                    onClicked: backend.probeDownload(downloadUrlField.text, downloadDestField.text)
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

                                ActionButton {
                                    objectName: "browseDownloadButton"
                                    text: qsTr("Browse")
                                    enabled: !backend.downloadActive
                                    onClicked: backend.pickDownloadFolder()
                                }

                                ActionButton {
                                    objectName: "formatButton"
                                    text: qsTr("Format: %1").arg(backend.downloadFormat)
                                    enabled: !backend.downloadActive
                                    onClicked: backend.cycleDownloadFormat()
                                }

                                CheckBox {
                                    objectName: "playlistSubfolderCheck"
                                    text: qsTr("Playlist subfolder")
                                    checked: backend.createPlaylistSubfolder
                                    enabled: !backend.downloadActive
                                    focusPolicy: Qt.NoFocus
                                    onToggled: backend.togglePlaylistSubfolder()
                                    HoverHandler { cursorShape: parent.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor }
                                }

                                CheckBox {
                                    objectName: "forceRedownloadCheck"
                                    text: qsTr("Re-download anyway")
                                    checked: backend.forceRedownload
                                    enabled: !backend.downloadActive
                                    focusPolicy: Qt.NoFocus
                                    onToggled: backend.toggleForceRedownload()
                                    HoverHandler { cursorShape: parent.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor }
                                }

                                ActionButton {
                                    objectName: "selectAllButton"
                                    text: backend.allDownloadItemsSelected ? qsTr("Deselect All") : qsTr("Select All")
                                    enabled: backend.downloadItems.length > 0 && !backend.downloadActive
                                    onClicked: backend.selectAllDownloadItems(!backend.allDownloadItemsSelected)
                                }

                                ActionButton {
                                    id: downloadStartButton
                                    objectName: "downloadStartButton"
                                    visible: !backend.downloadActive
                                    text: qsTr("Download Selected")
                                    highlighted: true
                                    enabled: backend.canStartDownload && downloadUrlField.text.trim() !== ""
                                    onClicked: backend.startDownload(downloadUrlField.text, downloadDestField.text)
                                }

                                ActionButton {
                                    objectName: "cancelDownloadButton"
                                    visible: backend.downloadActive
                                    text: qsTr("Cancel")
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
                                        color: dlHover.hovered ? win.hoverTint : "transparent"
                                        Behavior on color { ColorAnimation { duration: 90 } }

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

                                ActionButton {
                                    objectName: "openDownloadedButton"
                                    text: qsTr("Open in Collection")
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
                                            ActionButton {
                                                text: qsTr("Browse")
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
                                            ActionButton {
                                                text: qsTr("Browse")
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
                                            ActionButton {
                                                objectName: "toggleApiKeyButton"
                                                text: win.showApiKey ? qsTr("Hide") : qsTr("Show")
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

                                // 5. Optional AI Assist (only for unmatched/ambiguous tracks)
                                Rectangle {
                                    Layout.fillWidth: true
                                    implicitHeight: aiCfgCol.implicitHeight + 28
                                    radius: Math.max(4, theme.radius)
                                    color: win.surfaceBg
                                    border.color: win.borderCol
                                    border.width: 1

                                    ColumnLayout {
                                        id: aiCfgCol
                                        anchors.fill: parent
                                        anchors.margins: 14
                                        spacing: 10

                                        RowLayout {
                                            spacing: 8
                                            BulkIcon { name: "ai"; size: 16; iconColor: theme.accent }
                                            Label { text: qsTr("AI Assist (Optional)"); font.bold: true; color: theme.accent }
                                        }

                                        CheckBox {
                                            id: cfgAiEnabledCheck
                                            objectName: "cfgAiEnabledCheck"
                                            text: qsTr("Enable optional AI Assist (only for unmatched or ambiguous tracks)")
                                            checked: backend.configAiEnabled
                                        }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 10

                                            Label { text: qsTr("Provider:"); color: win.mutedCol }
                                            ComboBox {
                                                id: cfgAiProviderCombo
                                                objectName: "cfgAiProviderCombo"
                                                Layout.fillWidth: true
                                                model: backend.discoveredAiProviders
                                                textRole: "displayLabel"
                                                currentIndex: {
                                                    var list = backend.discoveredAiProviders;
                                                    if (!list) return -1;
                                                    for (var i = 0; i < list.length; ++i) {
                                                        if (list[i].id === backend.configAiProvider)
                                                            return i;
                                                    }
                                                    // Auto-select first installed harness when none configured yet
                                                    for (var j = 0; j < list.length; ++j) {
                                                        if (list[j].installed && list[j].kind === "harness")
                                                            return j;
                                                    }
                                                    return list.length > 0 ? 0 : -1;
                                                }
                                            }

                                            ActionButton {
                                                objectName: "refreshAiProvidersButton"
                                                text: qsTr("Refresh")
                                                enabled: !backend.busy
                                                onClicked: backend.discoverAiProviders()
                                            }
                                        }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 10

                                            Label { text: qsTr("Model:"); color: win.mutedCol }
                                            ComboBox {
                                                id: cfgAiModelCombo
                                                objectName: "cfgAiModelCombo"
                                                Layout.fillWidth: true
                                                model: (win.selectedAiProvider && win.selectedAiProvider.models) ? win.selectedAiProvider.models : []
                                                textRole: "label"
                                                currentIndex: {
                                                    var ms = (win.selectedAiProvider && win.selectedAiProvider.models) ? win.selectedAiProvider.models : [];
                                                    for (var i = 0; i < ms.length; ++i) {
                                                        if (ms[i].id === backend.configAiModel)
                                                            return i;
                                                    }
                                                    return ms.length > 0 ? 0 : -1;
                                                }
                                            }
                                        }

                                        Label {
                                            Layout.fillWidth: true
                                            visible: win.selectedAiProvider !== null && win.selectedAiProvider.kind === "harness"
                                            font.pixelSize: 11
                                            color: (win.selectedAiProvider && win.selectedAiProvider.installed)
                                                   ? (theme.colors.green || win.mutedCol)
                                                   : (theme.colors.yellow || win.mutedCol)
                                            text: (win.selectedAiProvider && win.selectedAiProvider.installed)
                                                  ? qsTr("Detected harness: %1 (no API key needed)").arg(win.selectedAiProvider.binaryPath)
                                                  : qsTr("CLI not found in PATH — install it or pick another detected provider")
                                            wrapMode: Text.Wrap
                                        }

                                        TextField {
                                            id: cfgAiBaseUrlField
                                            objectName: "cfgAiBaseUrlField"
                                            visible: win.selectedAiProvider !== null && win.selectedAiProvider.needsBaseUrl
                                            Layout.fillWidth: true
                                            text: backend.configAiBaseUrl
                                            placeholderText: qsTr("Base URL (e.g. http://127.0.0.1:11434/v1 for Ollama)")
                                        }

                                        RowLayout {
                                            Layout.fillWidth: true
                                            visible: win.selectedAiProvider !== null && win.selectedAiProvider.needsApiKey
                                            spacing: 10
                                            TextField {
                                                id: cfgAiApiKeyField
                                                objectName: "cfgAiApiKeyField"
                                                Layout.fillWidth: true
                                                text: backend.configAiApiKey
                                                echoMode: win.showAiApiKey ? TextInput.Normal : TextInput.Password
                                                placeholderText: qsTr("AI API key (optional, masked, never logged)")
                                            }
                                            ActionButton {
                                                objectName: "toggleAiApiKeyButton"
                                                text: win.showAiApiKey ? qsTr("Hide") : qsTr("Show")
                                                onClicked: win.showAiApiKey = !win.showAiApiKey
                                            }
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

                        Rectangle {
                            implicitWidth: shortcutsLabel.implicitWidth + 14
                            implicitHeight: 22
                            radius: 4
                            color: shortcutsMouse.containsMouse ? win.hoverTint : "transparent"
                            Behavior on color { ColorAnimation { duration: 100 } }

                            Label {
                                id: shortcutsLabel
                                anchors.centerIn: parent
                                text: qsTr("? Shortcuts")
                                color: shortcutsMouse.containsMouse ? theme.foreground : win.mutedCol
                                font.pixelSize: 11
                            }

                            MouseArea {
                                id: shortcutsMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: help.opened ? help.close() : help.open()
                            }
                        }
                    }
                }
            }
        }
    }

    Popup {
        id: trackFixPopup
        objectName: "trackFixPopup"
        anchors.centerIn: Overlay.overlay
        width: Math.min(720, win.width - 64)
        modal: true
        focus: true
        padding: 20
        background: Rectangle {
            color: theme.background
            border.color: win.borderCol
            border.width: 1
            radius: Math.max(6, theme.radius)
        }

        ColumnLayout {
            width: parent.width
            spacing: 12

            RowLayout {
                Layout.fillWidth: true
                Label {
                    Layout.fillWidth: true
                    text: qsTr("Fix Track Metadata")
                    font.pixelSize: 16
                    font.bold: true
                }
                ActionButton {
                    text: qsTr("Close")
                    implicitHeight: 30
                    onClicked: trackFixPopup.close()
                }
            }

            Label {
                Layout.fillWidth: true
                text: backend.activeFixFile
                font.pixelSize: 11
                color: win.mutedCol
                elide: Text.ElideMiddle
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                TextField {
                    id: trackFixSearchField
                    objectName: "trackFixSearchField"
                    Layout.fillWidth: true
                    placeholderText: qsTr("Search artist, song, or album...")
                    onAccepted: backend.searchTrackManual(text)
                }
                ActionButton {
                    objectName: "trackFixSearchButton"
                    text: backend.manualSearchBusy ? qsTr("Searching…") : qsTr("Search")
                    highlighted: true
                    enabled: !backend.manualSearchBusy && trackFixSearchField.text.trim() !== ""
                    onClicked: backend.searchTrackManual(trackFixSearchField.text)
                }
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: 210
                radius: Math.max(4, theme.radius)
                color: win.surfaceBg
                border.color: win.borderCol
                border.width: 1

                ListView {
                    anchors.fill: parent
                    anchors.margins: 6
                    clip: true
                    model: backend.manualSearchResults
                    spacing: 6
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
                    delegate: Rectangle {
                        required property var modelData
                        required property int index
                        width: ListView.view.width
                        height: 54
                        radius: Math.max(4, theme.radius)
                        color: srHover.hovered ? win.hoverTint : "transparent"
                        HoverHandler { id: srHover }

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 8
                            anchors.rightMargin: 8
                            spacing: 10

                            Image {
                                Layout.preferredWidth: 42
                                Layout.preferredHeight: 42
                                asynchronous: true
                                cache: true
                                fillMode: Image.PreserveAspectCrop
                                source: modelData.coverUrl
                            }

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                Label {
                                    Layout.fillWidth: true
                                    text: modelData.title
                                    font.bold: true
                                    elide: Text.ElideRight
                                }
                                Label {
                                    Layout.fillWidth: true
                                    text: modelData.artist + " · " + modelData.album
                                          + (modelData.year !== "" ? " (" + modelData.year + ")" : "")
                                          + " · [" + modelData.source + "]"
                                    font.pixelSize: 11
                                    color: win.mutedCol
                                    elide: Text.ElideRight
                                }
                            }

                            ActionButton {
                                text: qsTr("Use")
                                highlighted: true
                                implicitHeight: 30
                                leftPadding: 12
                                rightPadding: 12
                                onClicked: {
                                    backend.applyManualSearchResult(index);
                                    trackFixPopup.close();
                                }
                            }
                        }
                    }
                }
            }

            Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: win.borderCol; opacity: 0.6 }

            Label {
                text: qsTr("Manual Edit")
                font.pixelSize: 12
                font.bold: true
                color: theme.accent
            }

            GridLayout {
                Layout.fillWidth: true
                columns: 2
                columnSpacing: 10
                rowSpacing: 8

                TextField { id: fixTitleField; Layout.fillWidth: true; placeholderText: qsTr("Title") }
                TextField { id: fixArtistField; Layout.fillWidth: true; placeholderText: qsTr("Artist") }
                TextField { id: fixAlbumField; Layout.fillWidth: true; placeholderText: qsTr("Album") }
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8
                    TextField { id: fixYearField; Layout.fillWidth: true; placeholderText: qsTr("Year") }
                    TextField { id: fixTrackNumField; Layout.preferredWidth: 90; placeholderText: qsTr("Track #") }
                }
            }

            TextField {
                id: fixFilenameField
                Layout.fillWidth: true
                placeholderText: qsTr("New filename")
            }

            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                ActionButton {
                    objectName: "saveManualEditButton"
                    text: qsTr("Save Edit")
                    highlighted: true
                    onClicked: {
                        backend.saveManualTrackEdit(fixTitleField.text, fixArtistField.text, fixAlbumField.text,
                                                    fixYearField.text, fixTrackNumField.text, fixFilenameField.text);
                        trackFixPopup.close();
                    }
                }
            }
        }
    }

    Popup {
        id: formatUsbPopup
        objectName: "formatUsbPopup"
        anchors.centerIn: Overlay.overlay
        width: Math.min(win.width - 64, 560)
        modal: true
        focus: true
        padding: 20
        property string selectedDevice: ""
        property string selectedSummary: ""
        background: Rectangle {
            color: theme.background
            border.color: formatUsbPopup.selectedDevice !== "" ? (theme.colors.red || theme.accent) : win.borderCol
            radius: theme.radius
        }

        ColumnLayout {
            width: parent.width
            spacing: 12

            RowLayout {
                Layout.fillWidth: true
                Label {
                    Layout.fillWidth: true
                    text: qsTr("Format USB Drive as exFAT")
                    font.pixelSize: 15
                    font.bold: true
                }
                ActionButton {
                    text: qsTr("Refresh")
                    onClicked: backend.refreshUsbDevices()
                }
                ActionButton {
                    text: qsTr("Close")
                    onClicked: formatUsbPopup.close()
                }
            }

            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                font.pixelSize: 11
                color: win.mutedCol
                text: qsTr("Only removable USB drives are shown. System disks are never listed.")
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: 150
                radius: Math.max(4, theme.radius)
                color: win.surfaceBg
                border.color: win.borderCol

                ListView {
                    anchors.fill: parent
                    clip: true
                    model: backend.usbDevices
                    delegate: Rectangle {
                        required property var modelData
                        width: ListView.view.width
                        height: 44
                        color: formatUsbPopup.selectedDevice === modelData.device ? Qt.rgba(theme.accent.r, theme.accent.g, theme.accent.b, 0.2) : "transparent"

                        MouseArea {
                            anchors.fill: parent
                            onClicked: {
                                formatUsbPopup.selectedDevice = modelData.device;
                                formatUsbPopup.selectedSummary = modelData.device + " — " + modelData.model + " (" + modelData.size + ")";
                            }
                        }

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 12
                            anchors.rightMargin: 12
                            spacing: 10
                            Label {
                                text: modelData.device
                                font.bold: true
                                color: theme.accent
                            }
                            Label {
                                Layout.fillWidth: true
                                text: modelData.model + " · " + modelData.size + " · " + modelData.fstype + " (" + modelData.mountpoint + ")"
                                elide: Text.ElideRight
                                font.pixelSize: 12
                            }
                        }
                    }
                }

                Label {
                    anchors.centerIn: parent
                    visible: backend.usbDevices.length === 0
                    text: qsTr("No removable USB drives detected")
                    color: win.mutedCol
                }
            }

            TextField {
                id: usbFormatLabelField
                Layout.fillWidth: true
                text: "CHEVELLE"
                placeholderText: qsTr("Volume label (max 11 ASCII chars)")
            }

            Label {
                Layout.fillWidth: true
                visible: formatUsbPopup.selectedDevice !== ""
                wrapMode: Text.Wrap
                font.bold: true
                font.pixelSize: 12
                color: theme.colors.red || theme.accent
                text: qsTr("WARNING: All data on %1 will be permanently erased!").arg(formatUsbPopup.selectedSummary)
            }

            RowLayout {
                Layout.fillWidth: true
                Item { Layout.fillWidth: true }
                ActionButton {
                    text: qsTr("Cancel")
                    onClicked: formatUsbPopup.close()
                }
                ActionButton {
                    objectName: "confirmFormatUsbButton"
                    text: qsTr("Confirm Format exFAT")
                    highlighted: true
                    enabled: formatUsbPopup.selectedDevice !== "" && !backend.busy
                    onClicked: {
                        backend.formatUsbExfat(formatUsbPopup.selectedDevice, usbFormatLabelField.text);
                        formatUsbPopup.close();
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
