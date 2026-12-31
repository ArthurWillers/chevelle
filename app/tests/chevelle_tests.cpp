#include <QDir>
#include <QFile>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocalServer>
#include <QLocalSocket>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickItem>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QRegularExpression>
#include <QTemporaryDir>
#include <QtTest>

#include "backend.h"
#include "folderpicker.h"
#include "theme.h"
#include "translator.h"

namespace {

class FakeFolderPicker : public FolderPicker {
public:
    QString nextPath;
    int calls = 0;

    void pickDirectory(const QString &,
                       const QString &,
                       std::function<void(const QString &path, const QString &error)> onResult) override {
        ++calls;
        onResult(nextPath, QString());
    }
};

bool write(const QString &path, const QByteArray &contents) {
    QFile file(path);
    return file.open(QIODevice::WriteOnly) && file.write(contents) == contents.size();
}

int lines(const QString &path) {
    QFile file(path);
    return file.open(QIODevice::ReadOnly) ? file.readAll().count('\n') : 0;
}

// The window's item with this objectName. What a Repeater, ListView or Loader
// makes isn't a QObject child of the window, so findChild never finds it; walk
// the items instead. Popups aren't items: find those with findChild.
QQuickItem *item(QQuickItem *from, const QString &name) {
    for (auto *child : from->childItems()) {
        if (child->objectName() == name)
            return child;
        if (auto *found = item(child, name))
            return found;
    }
    return nullptr;
}

// A hyprctl that answers with response.json beside it and counts its calls.
QString fakeHyprctl(const QString &directory) {
    const QString command = directory + "/hyprctl";
    write(command, "#!/bin/bash\necho >> '" + directory.toUtf8() + "/calls'\ncat '" + directory.toUtf8()
                       + "/response.json'\n");
    QFile::setPermissions(command, QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner);
    return command;
}

QJsonObject readCatalog(const QString &path) {
    QFile file(path);
    return file.open(QIODevice::ReadOnly) ? QJsonDocument::fromJson(file.readAll()).object() : QJsonObject();
}

// The placeholders in a text, sorted: %1 to %99, and the count (%n, %Ln).
QStringList placeholders(const QString &text) {
    static const QRegularExpression placeholder("%L?(?:[1-9][0-9]?|n)");
    QStringList found;
    for (auto it = placeholder.globalMatch(text); it.hasNext();)
        found << it.next().captured();
    found.sort();
    return found;
}

// Every text the sources hand to qsTr() or tr(), and whether a call passes it
// a count. It walks the code a token at a time, so a string never hides a
// comment or the other way round, C++'s adjacent literals join, and QML's
// single quotes count. A text that isn't a literal can't be in a catalog.
QMap<QString, bool> translatables(const QString &folder, QStringList *problems) {
    QMap<QString, bool> found;
    for (const QFileInfo &info : QDir(folder).entryInfoList({"*.qml", "*.js", "*.cpp", "*.h"}, QDir::Files)) {
        QFile file(info.filePath());
        if (!file.open(QIODevice::ReadOnly))
            continue;
        const QString code = QString::fromUtf8(file.readAll());
        qsizetype i = 0;
        auto literal = [&](QString *text) {
            const QChar quote = code[i++];
            for (; i < code.size() && code[i] != quote; ++i) {
                if (code[i] == '\\' && i + 1 < code.size()) {
                    const QChar escaped = code[++i];
                    const int digits = escaped == 'u' ? 4 : escaped == 'x' ? 2 : 0;
                    bool hex = false;
                    const ushort unit = code.mid(i + 1, digits).toUShort(&hex, 16);
                    if (digits && hex) {
                        *text += QChar(unit);
                        i += digits;
                    } else {
                        *text += escaped == 'n' ? QChar('\n') : escaped == 't' ? QChar('\t') : escaped;
                    }
                } else {
                    *text += code[i];
                }
            }
            ++i;
        };
        auto skipSpace = [&] {
            while (i < code.size() && code[i].isSpace())
                ++i;
        };
        while (i < code.size()) {
            const QChar c = code[i];
            if (code.mid(i, 2) == "//") {
                i = code.indexOf('\n', i);
                if (i < 0)
                    break;
            } else if (code.mid(i, 2) == "/*") {
                i = code.indexOf("*/", i + 2);
                if (i < 0)
                    break;
                i += 2;
            } else if (c == '"' || c == '\'') {
                QString skipped;
                literal(&skipped);
            } else if (c.isLetter() || c == '_') {
                const qsizetype start = i;
                while (i < code.size() && (code[i].isLetterOrNumber() || code[i] == '_'))
                    ++i;
                const QString word = code.mid(start, i - start);
                skipSpace();
                if ((word != "qsTr" && word != "tr") || i >= code.size() || code[i] != '(')
                    continue;
                ++i;
                skipSpace();
                if (i >= code.size() || (code[i] != '"' && code[i] != '\'')) {
                    *problems << info.fileName() + ": not a literal: " + code.mid(start, 40);
                    continue;
                }
                QString text;
                do {
                    literal(&text);
                    skipSpace();
                } while (i < code.size() && code[i] == '"');
                // The arguments after the text, to the call's closing parenthesis.
                int depth = 0, commas = 0;
                while (i < code.size()) {
                    const QChar d = code[i];
                    if (d == '"' || d == '\'') {
                        QString skipped;
                        literal(&skipped);
                        continue;
                    }
                    if (d == '(' || d == '[' || d == '{')
                        ++depth;
                    else if ((d == ')' || d == ']' || d == '}') && depth-- == 0)
                        break;
                    else if (d == ',' && depth == 0)
                        ++commas;
                    ++i;
                }
                found[text] = found.value(text) || commas >= 2;
            } else {
                ++i;
            }
        }
    }
    return found;
}

} // namespace

class ChevelleTests : public QObject {
    Q_OBJECT

private slots:
    void initTestCase() { QQuickStyle::setStyle("Material"); }

    void backendConsumesCoreJsonContract() {
        QTemporaryDir dir;
        const QString fakeCore = dir.filePath("fake-chevelle");
        QVERIFY(write(fakeCore,
                      "#!/bin/sh\n"
                      "case \"$1\" in\n"
                      "  scan)\n"
                      "    echo '{\"root\":\"/tmp\",\"tracks\":[{\"path\":\"/tmp/01.flac\",\"filename\":\"01.flac\",\"duration_seconds\":185.0,\"tag_state\":\"untagged\",\"tags\":{\"title\":null,\"artist\":null,\"album\":null,\"has_cover\":false}}],\"warnings\":[]}'\n"
                      "    ;;\n"
                      "  plan-discs)\n"
                      "    echo '{\"root\":\"/tmp\",\"mode\":\"sequential\",\"capacity_minutes\":79.5,\"total_tracks\":1,\"total_seconds\":185.0,\"discs\":[{\"id\":1,\"total_seconds\":185.0,\"total_formatted\":\"03:05\",\"overflow\":false,\"near_limit\":false,\"tracks\":[{\"path\":\"/tmp/01.flac\",\"title\":\"01\",\"display_title\":\"01\",\"duration_seconds\":185.0,\"duration_formatted\":\"03:05\"}]}],\"warnings\":[]}'\n"
                      "    ;;\n"
                      "  drives)\n"
                      "    echo '{\"drives\":[]}'\n"
                      "    ;;\n"
                      "  identify)\n"
                      "    echo '{\"target\":\"/tmp\",\"fpcalc_available\":false,\"used_text_fallback\":true,\"warnings\":[\"fpcalc (Chromaprint) is not installed\"],\"decision\":{\"decision\":\"selected\",\"chosen\":{\"candidate\":{\"release_mbid\":\"rel-1\",\"release_group_mbid\":\"rg-1\",\"title\":\"Demo Album\",\"album_artist\":\"Demo Artist\",\"date\":\"1999\",\"status\":\"Official\",\"secondary_types\":[],\"disc_count\":1,\"tracks\":[],\"match_confidence\":0.95,\"from_text_fallback\":false},\"score\":210,\"reasons\":[]},\"alternatives\":[]},\"plan\":{\"release_mbid\":\"rel-1\",\"release_group_mbid\":\"rg-1\",\"album_title\":\"Demo Album\",\"album_artist\":\"Demo Artist\",\"year\":1999,\"file_plans\":[{\"path\":\"/tmp/01.flac\",\"before\":{\"has_cover\":false},\"after\":{\"title\":\"Track One\",\"album\":\"Demo Album\",\"track_number\":1,\"track_total\":1,\"has_cover\":true},\"matched_by\":\"title\"}],\"unmatched_files\":[],\"missing_tracks\":[],\"cover_art_url\":\"\"}}'\n"
                      "    ;;\n"
                      "  ai-assist)\n"
                      "    echo '{\"target\":\"/tmp\",\"fpcalc_available\":false,\"used_text_fallback\":true,\"per_track\":true,\"warnings\":[\"AI verified 1 track(s) and suggested 1 correction(s)\"],\"decision\":{\"decision\":\"none\",\"reason\":\"AI suggested 1 correction(s) out of 1 verified track(s).\"},\"plan\":{\"release_mbid\":\"per-track\",\"release_group_mbid\":\"\",\"album_title\":\"AI Verification (1 corrections)\",\"album_artist\":\"AI suggestion — review before applying\",\"year\":null,\"file_plans\":[{\"path\":\"/tmp/01.flac\",\"before\":{\"has_cover\":false},\"after\":{\"title\":\"Corrected Track\",\"artist\":\"Demo Artist\",\"album\":\"Original Studio Album\",\"year\":1999,\"track_number\":1,\"track_total\":10,\"has_cover\":true},\"matched_by\":\"ai_suggestion\"}],\"unmatched_files\":[],\"missing_tracks\":[],\"cover_art_url\":\"\"}}'\n"
                      "    ;;\n"
                      "  tag-apply)\n"
                      "    echo '{\"applied_files\":1,\"backup_path\":\"/tmp/backup.json\",\"cover_embedded\":false}'\n"
                      "    ;;\n"
                      "  tag-undo)\n"
                      "    echo '{\"restored_files\":1,\"backup_path\":\"/tmp/backup.json\"}'\n"
                      "    ;;\n"
                      "  download-probe)\n"
                      "    echo '{\"url\":\"https://example.com/pl\",\"is_playlist\":true,\"title\":\"Demo Playlist\",\"uploader\":\"Band\",\"item_count\":2,\"total_duration_seconds\":300.0,\"items\":[{\"index\":1,\"id\":\"1\",\"title\":\"First\",\"duration_seconds\":120.0,\"already_downloaded\":false},{\"index\":2,\"id\":\"2\",\"title\":\"Second\",\"duration_seconds\":180.0,\"already_downloaded\":true}]}'\n"
                      "    ;;\n"
                      "  download)\n"
                      "    echo '{\"type\":\"progress\",\"item_index\":1,\"playlist_index\":1,\"total_items\":1,\"status\":\"downloading\",\"item_percent\":50.0,\"overall_percent\":50.0,\"speed\":\"2.0MiB/s\",\"eta\":\"00:02\",\"title\":\"First\",\"message\":\"\",\"completed\":false,\"error\":null}'\n"
                      "    echo '{\"type\":\"progress\",\"item_index\":1,\"playlist_index\":1,\"total_items\":1,\"status\":\"completed\",\"item_percent\":100.0,\"overall_percent\":100.0,\"speed\":null,\"eta\":null,\"title\":\"First\",\"message\":\"\",\"completed\":false,\"error\":null}'\n"
                      "    echo '{\"type\":\"summary\",\"url\":\"https://example.com/pl\",\"dest_dir\":\"/tmp/dl\",\"format\":\"mp3\",\"downloaded_files\":[\"/tmp/dl/01 - First.mp3\"]}'\n"
                      "    ;;\n"
                      "  plan-usb)\n"
                      "    echo '{\"capacity\":\"8gb\",\"capacity_bytes\":8589934592,\"layout\":\"flat\",\"total_tracks\":1,\"total_bytes\":1048576,\"total_mb\":1.0,\"fits\":true,\"entries\":[{\"source_path\":\"/tmp/01.mp3\",\"relative_dest\":\"01_First.mp3\",\"size_bytes\":1048576,\"title\":\"First\"}]}'\n"
                      "    ;;\n"
                      "  export-usb)\n"
                      "    echo '{\"dest_dir\":\"/tmp/usb\",\"copied_files\":1,\"total_bytes\":1048576}'\n"
                      "    ;;\n"
                      "  config-get)\n"
                      "    echo '{\"config_path\":\"/tmp/config.toml\",\"fpcalc_available\":false,\"preferences\":{\"burn_device\":\"/dev/sr1\",\"burn_speed\":8,\"burn_eject\":true,\"normalize_audio\":true,\"cd_text\":true,\"verify_after_burn\":false,\"split_mode\":\"sequential\",\"source_path\":\"/tmp/music\",\"dest_path\":null,\"acoustid_api_key\":\"demo-key\",\"download_format\":\"mp3\",\"download_quality\":\"320k\",\"download_dir\":\"/tmp/dl\",\"download_skip_existing\":true,\"download_playlist_subfolder\":true,\"download_cookies_browser\":\"\"}}'\n"
                      "    ;;\n"
                      "  config-set)\n"
                      "    cat >/dev/null\n"
                      "    echo '{\"saved\":true,\"config_path\":\"/tmp/config.toml\"}'\n"
                      "    ;;\n"
                      "esac\n"));
        QFile::setPermissions(fakeCore, QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner);

        Backend backend;
        backend.setCoreBinary(fakeCore);

        backend.refreshDrives();
        QTRY_VERIFY(!backend.busy());
        QVERIFY(!backend.hasLocalDrive());

        backend.openFolder("/tmp");
        QTRY_COMPARE(backend.tracks().size(), 1);
        QTRY_COMPARE(backend.discs().size(), 1);
        QVERIFY(backend.allDiscsExpanded());
        backend.toggleDiscExpanded(1);
        QVERIFY(!backend.allDiscsExpanded());
        backend.setAllDiscsExpanded(true);
        QVERIFY(backend.allDiscsExpanded());

        backend.identifyCollection();
        QTRY_VERIFY(backend.canApplyTags());
        QCOMPARE(backend.identifyWarnings().size(), 1);
        QCOMPARE(backend.albumTitle(), QString("Demo Album"));
        QCOMPARE(backend.tagPreview().size(), 1);
        // Default grouping is "album": 1 header + 1 track row
        QCOMPARE(backend.previewGroupMode(), QString("album"));
        QCOMPARE(backend.groupedTagPreview().size(), 2);
        QVERIFY(backend.groupedTagPreview().at(0).toMap().value("isGroupHeader").toBool());
        const QString grpKey = backend.groupedTagPreview().at(0).toMap().value("groupKey").toString();
        backend.toggleTagPreviewGroup(grpKey);
        QCOMPARE(backend.tagPreviewSelectedCount(), 0);
        backend.toggleTagPreviewGroup(grpKey);
        QCOMPARE(backend.tagPreviewSelectedCount(), 1);
        backend.setPreviewGroupMode("flat");
        QCOMPARE(backend.groupedTagPreview().size(), 1);
        backend.setPreviewGroupMode("album");
        backend.dismissIdentifyWarnings();
        QCOMPARE(backend.identifyWarnings().size(), 0);
        QCOMPARE(backend.identifyReason(), QString());

        // Verify with AI button is available once matched tracks exist
        QVERIFY(backend.canVerifyWithAi());
        backend.loadConfig();
        QTRY_COMPARE(backend.configBurnDevice(), QString("/dev/sr1"));
        backend.saveConfig({{"ai_enabled", true}, {"ai_provider", "opencode"}});
        QTRY_COMPARE(backend.configFeedback(), QString("Saved"));
        QTRY_VERIFY(!backend.busy());
        backend.verifyMatchesWithAi();
        QTRY_VERIFY2(backend.statusMessage().contains("AI suggested 1 correction"), qPrintable(backend.statusMessage()));
        QCOMPARE(backend.tagPreview().at(0).toMap().value("afterTitle").toString(), QString("Corrected Track"));
        QCOMPARE(backend.tagPreview().at(0).toMap().value("sourceBadge").toString(), QString("AI"));

        backend.applyTags();
        QTRY_VERIFY(backend.canUndoTags());

        backend.undoTags();
        QTRY_VERIFY(!backend.canUndoTags());

        // Default download format must be mp3
        QCOMPARE(backend.downloadFormat(), QString("mp3"));

        // Probe-first enforcement: cannot start download before listing tracks
        QVERIFY(!backend.canStartDownload());

        backend.probeDownload("https://example.com/pl", "/tmp/dl");
        QTRY_COMPARE(backend.downloadItems().size(), 2);
        QCOMPARE(backend.downloadTitle(), QString("Demo Playlist"));
        // Item 2 is already_downloaded -> unchecked by default, item 1 selected
        QCOMPARE(backend.downloadSelectedCount(), 1);
        QVERIFY(backend.canStartDownload());
        QCOMPARE(backend.downloadItems().at(1).toMap().value("statusLabel").toString(), QString("Downloaded"));

        backend.selectAllDownloadItems(false);
        QCOMPARE(backend.downloadSelectedCount(), 0);
        QVERIFY(!backend.canStartDownload());
        backend.selectAllDownloadItems(true);
        QCOMPARE(backend.downloadSelectedCount(), 2);
        QVERIFY(backend.allDownloadItemsSelected());

        backend.toggleDownloadItem(2);
        QVERIFY(!backend.downloadItems().at(1).toMap().value("selected").toBool());
        QCOMPARE(backend.downloadSelectedCount(), 1);

        backend.startDownload("https://example.com/pl", "/tmp/dl");
        QTRY_COMPARE(backend.downloadDoneDir(), QString("/tmp/dl"));
        QCOMPARE(backend.downloadOverallPercent(), 100.0);
        QCOMPARE(backend.downloadItems().at(0).toMap().value("status").toString(), QString("completed"));

        // USB Pendrive mode + native folder picker injection
        FakeFolderPicker fakePicker;
        backend.setFolderPicker(&fakePicker);
        fakePicker.nextPath = "/tmp/picked_dl";
        backend.pickDownloadFolder();
        QCOMPARE(backend.downloadDest(), QString("/tmp/picked_dl"));
        fakePicker.nextPath = "/tmp/picked_usb";
        backend.pickUsbFolder();
        QCOMPARE(backend.usbDest(), QString("/tmp/picked_usb"));
        QCOMPARE(fakePicker.calls, 2);

        backend.toggleTargetMedia();
        QCOMPARE(backend.targetMedia(), QString("usb"));
        QTRY_COMPARE(backend.usbEntries().size(), 1);
        QVERIFY(backend.usbFits());
        backend.exportUsb("/tmp/usb");
        QTRY_VERIFY(backend.statusMessage().contains("Exported 1"));

        // Settings loadConfig + saveConfig via CLI JSON (never touches user's real config.toml)
        backend.loadConfig();
        QTRY_COMPARE(backend.configBurnDevice(), QString("/dev/sr1"));
        QCOMPARE(backend.configBurnSpeed(), 8);
        QVERIFY(backend.hasAcoustIdKey());

        backend.saveConfig({{"burn_device", "/dev/sr2"}, {"burn_speed", 16}});
        QTRY_COMPARE(backend.configFeedback(), QString("Saved"));
    }

    void themeFallsBack() {
        QTemporaryDir dir;
        Theme theme(dir.path());
        QCOMPARE(theme.accent(), QColor("#FFD60A"));
        QCOMPARE(theme.accentForeground(), QColor("black"));
        QVERIFY(!theme.light());
        QCOMPARE(theme.radius(), 0);
    }

    void themeReadsThePalette() {
        QTemporaryDir dir;
        QVERIFY(QDir(dir.path()).mkpath("theme"));
        QVERIFY(write(dir.path() + "/theme/colors.toml", "mode = \"light\"\n"
                                                         "theme_type = \"dark\"\n"
                                                         "accent = \"#112233\"\n"
                                                         "bg = #fafafa # paper\n"
                                                         "foreground = '#202020'\n"
                                                         "color1 = \"#aa0000\"\n"));

        Theme theme(dir.path());
        QCOMPARE(theme.accent(), QColor("#112233"));
        QCOMPARE(theme.accentForeground(), QColor("white"));
        QCOMPARE(theme.background(), QColor("#fafafa"));
        QCOMPARE(theme.foreground(), QColor("#202020"));
        QCOMPARE(theme.colors().value("red").value<QColor>(), QColor("#aa0000"));
        QVERIFY(theme.light());
    }

    void themeAsksHyprlandAgainOnlyWhenItReloads() {
        // The fake Hyprland lives outside the theme directory, whose changes
        // the Theme also follows.
        QTemporaryDir dir, hypr;
        const QString command = fakeHyprctl(hypr.path());
        QVERIFY(write(hypr.filePath("response.json"), "{\"int\":4}"));
        QLocalServer events;
        QVERIFY(events.listen(hypr.filePath("events.sock")));

        // Once on start, and once more when the event socket connects.
        Theme theme(dir.path(), nullptr, command, events.fullServerName());
        QTRY_VERIFY(events.hasPendingConnections());
        QLocalSocket *hyprland = events.nextPendingConnection();
        QTRY_COMPARE(lines(hypr.filePath("calls")), 2);
        QTRY_COMPARE(theme.radius(), 4);

        QVERIFY(write(hypr.filePath("response.json"), "{\"int\":10}"));
        QTest::qWait(300);
        QCOMPARE(lines(hypr.filePath("calls")), 2);
        // Events arrive in pieces; only a whole configreloaded line counts.
        hyprland->write("activewindow>>kitty,~\nconfigrel");
        hyprland->flush();
        QTest::qWait(100);
        QCOMPARE(lines(hypr.filePath("calls")), 2);
        hyprland->write("oaded>>\n");
        QTRY_COMPARE(theme.radius(), 10);
        QCOMPARE(lines(hypr.filePath("calls")), 3);
    }

    void themeReachesHyprlandOnceItListens() {
        QTemporaryDir dir, hypr;
        const QString command = fakeHyprctl(hypr.path());
        QVERIFY(write(hypr.filePath("response.json"), "{\"int\":4}"));
        Theme theme(dir.path(), nullptr, command, hypr.filePath("events.sock"));
        QTRY_COMPARE(theme.radius(), 4);

        QVERIFY(write(hypr.filePath("response.json"), "{\"int\":8}"));
        QLocalServer events;
        QVERIFY(events.listen(hypr.filePath("events.sock")));
        QTRY_VERIFY_WITH_TIMEOUT(events.hasPendingConnections(), 5000);
        QTRY_COMPARE(theme.radius(), 8);
    }

    void translatorFallsBackToEnglish() {
        QTemporaryDir dir;
        Translator translator(dir.path() + "/language", dir.path());
        QCOMPARE(translator.language(), QString("en"));
        QVERIFY(translator.translate("Main", "Save").isNull());
    }

    void translatorFollowsTheLanguageFile() {
        QTemporaryDir dir;
        QVERIFY(write(dir.path() + "/language", "pt-BR\n"));
        QVERIFY(write(dir.path() + "/pt.json", R"({"Save": "Guardar", "Open": "Abrir"})"));
        QVERIFY(write(dir.path() + "/pt-BR.json", R"({"Save": "Salvar"})"));

        Translator translator(dir.path() + "/language", dir.path());
        QCOMPARE(translator.language(), QString("pt-BR"));
        QCOMPARE(translator.translate("Main", "Save"), QString("Salvar"));
        QCOMPARE(translator.translate("Main", "Open"), QString("Abrir"));
        QVERIFY(translator.translate("Main", "Quit").isNull());
    }

    void translatorSeesAFirstPick() {
        // Before the first pick there is no ~/.config/omarchy to watch.
        QTemporaryDir dir;
        QVERIFY(write(dir.path() + "/da.json", R"({"Save": "Gem"})"));
        Translator translator(dir.path() + "/omarchy/language", dir.path());
        QVERIFY(QDir(dir.path()).mkpath("omarchy"));
        QVERIFY(write(dir.path() + "/omarchy/language", "da\n"));
        QTRY_COMPARE(translator.translate("Main", "Save"), QString("Gem"));
    }

    void translatorPicksPluralForms() {
        QTemporaryDir dir;
        QVERIFY(write(dir.path() + "/language", "ru\n"));
        QVERIFY(write(dir.path() + "/en.json", R"({"%n clips": {"one": "%n clip", "other": "%n clips"},
                                                   "%n files": {"one": "%n file", "other": "%n files"}})"));
        QVERIFY(write(dir.path() + "/ru.json", R"({"%n clips": {"one": "%n клип", "few": "%n клипа", "many": "%n клипов", "other": "%n клипа"}})"));

        Translator translator(dir.path() + "/language", dir.path());
        QCOMPARE(translator.translate("Main", "%n clips", nullptr, 21), QString("%n клип"));
        QCOMPARE(translator.translate("Main", "%n clips", nullptr, 22), QString("%n клипа"));
        QCOMPARE(translator.translate("Main", "%n clips", nullptr, 25), QString("%n клипов"));
        // An untranslated counted string falls back to English, with English rules.
        QCOMPARE(translator.translate("Main", "%n files", nullptr, 21), QString("%n files"));
    }

    void englishCatalogListsEveryString() {
        // en.json is what translators work from: every text the sources
        // translate is in it, as itself or, when counted, as its English
        // plural forms, and nothing else is.
        const QString sources = QFileInfo(QFINDTESTDATA("../src/Main.qml")).absolutePath();
        QStringList problems;
        const QMap<QString, bool> used = translatables(sources, &problems);
        const QJsonObject english = readCatalog(sources + "/i18n/en.json");
        for (auto it = used.begin(); it != used.end(); ++it) {
            const QJsonValue value = english.value(it.key());
            if (value.isUndefined())
                problems << "missing from en.json: " + it.key();
            else if (it.value() && (value.toObject().keys() != QStringList{"one", "other"}
                                    || value.toObject().value("other").toString() != it.key()))
                problems << "counted, so needs its one and other forms: " + it.key();
            else if (!it.value() && value.toString() != it.key())
                problems << "should be itself: " + it.key();
        }
        for (const QString &key : english.keys())
            if (!used.contains(key))
                problems << "in en.json but no source translates it: " + key;
        QVERIFY2(problems.isEmpty(), qPrintable(problems.join('\n')));
    }

    void catalogsMatchTheEnglishOne() {
        // A catalog may lack a string (it shows in English meanwhile), but what
        // it has translates something in en.json, with the same placeholders,
        // and a counted string has every form its language uses.
        const QString folder = QFileInfo(QFINDTESTDATA("../src/i18n/en.json")).absolutePath();
        const QJsonObject english = readCatalog(folder + "/en.json");
        QStringList problems;
        for (const QFileInfo &file : QDir(folder).entryInfoList({"*.json"}, QDir::Files)) {
            const QString code = file.completeBaseName();
            const QJsonObject catalog = readCatalog(file.filePath());
            if (catalog.isEmpty())
                problems << code + ": not a JSON object, or empty";
            // Some languages reach a form only at a million ("many" in French).
            QSet<QString> categories{"other", Translator::pluralCategory(code, 1000000)};
            for (long long n = 0; n <= 1000; ++n)
                categories << Translator::pluralCategory(code, n);
            for (auto it = catalog.begin(); it != catalog.end(); ++it) {
                const QString where = code + ": " + it.key() + ": ";
                const QJsonValue source = english.value(it.key());
                if (source.isUndefined()) {
                    problems << where + "not in en.json";
                } else if (source.isString()) {
                    if (!it.value().isString() || it.value().toString().isEmpty())
                        problems << where + "needs a translation";
                    else if (placeholders(it.value().toString()) != placeholders(it.key()))
                        problems << where + "has other placeholders than the English";
                } else {
                    const QJsonObject forms = it.value().toObject();
                    const QStringList wanted = placeholders(source.toObject().value("other").toString());
                    for (const QString &category : categories)
                        if (forms.value(category).toString().isEmpty())
                            problems << where + "needs its " + category + " form";
                    // A form other than "other" may say its number in words.
                    for (auto form = forms.begin(); form != forms.end(); ++form) {
                        const QStringList has = placeholders(form.value().toString());
                        QStringList needed = wanted;
                        if (form.key() != "other")
                            needed.removeIf([&](const QString &p) { return p.endsWith('n') && !has.contains(p); });
                        if (has != needed)
                            problems << where + form.key() + " has other placeholders than the English";
                    }
                }
            }
        }
        QVERIFY2(problems.isEmpty(), qPrintable(problems.join('\n')));
    }

    void windowLoadsAndAnswersTheKeyboard() {
        // A temp language and theme, so the test never depends on the desktop's.
        QTemporaryDir dir;
        Translator translator(dir.path() + "/language");
        QCoreApplication::installTranslator(&translator);
        Theme theme(dir.path());
        Backend backend;
        FakeFolderPicker fakePicker;
        backend.setFolderPicker(&fakePicker);

        QQmlApplicationEngine engine;
        QStringList warnings;
        connect(&engine, &QQmlEngine::warnings, this, [&](const QList<QQmlError> &errors) {
            for (const auto &error : errors)
                warnings << error.toString();
        });
        engine.rootContext()->setContextProperty("translator", &translator);
        engine.rootContext()->setContextProperty("theme", &theme);
        engine.rootContext()->setContextProperty("backend", &backend);
        engine.load(QUrl("qrc:/Main.qml"));
        QVERIFY(!engine.rootObjects().isEmpty());
        auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(window);
        QVERIFY(QTest::qWaitForWindowExposed(window));
        window->requestActivate();
        QVERIFY(QTest::qWaitForWindowActive(window));

        // Verify keyboard navigation between pages (1, 2, 3, 4, 5)
        QTest::keyClick(window, Qt::Key_2);
        QCOMPARE(window->property("mode").toInt(), 1);
        QTest::keyClick(window, Qt::Key_3);
        QCOMPARE(window->property("mode").toInt(), 2);
        QTest::keyClick(window, Qt::Key_4);
        QCOMPARE(window->property("mode").toInt(), 3);
        QTest::keyClick(window, Qt::Key_5);
        QCOMPARE(window->property("mode").toInt(), 4);
        QTest::keyClick(window, Qt::Key_1);
        QCOMPARE(window->property("mode").toInt(), 0);

        // The caption reads on the accent: black on the fallback yellow.
        auto *button = item(window->contentItem(), "openButton");
        QVERIFY(button);
        QCOMPARE(button->property("contentItem").value<QQuickItem *>()->property("color").value<QColor>(),
                 theme.accentForeground());

        // Pressing O invokes the native folder picker via Backend without blocking on a modal dialog.
        QTest::keyClick(window, 'O');
        QCOMPARE(fakePicker.calls, 1);

        // Sidebar logo renders the borderless wide 64x40 Chevelle pixel-art SVG.
        auto *logo = item(window->contentItem(), "sidebarLogoTile");
        QVERIFY(logo);
        QCOMPARE(logo->property("source").toUrl(), QUrl("qrc:/chevelle-logo.svg"));
        QVERIFY(logo->width() > logo->height());

        auto *help = window->findChild<QObject *>("help");
        QTest::keyClick(window, '?');
        QTRY_VERIFY(help->property("opened").toBool());
        // A Material popup animates out: `opened` drops at once, `visible` after.
        QTest::keyClick(window, Qt::Key_Escape);
        QTRY_VERIFY(!help->property("visible").toBool());

        QVERIFY2(warnings.isEmpty(), qPrintable(warnings.join('\n')));
        QCoreApplication::removeTranslator(&translator);
    }
};

QTEST_MAIN(ChevelleTests)
#include "chevelle_tests.moc"
