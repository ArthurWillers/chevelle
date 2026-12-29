#include "backend.h"

#include <QCoreApplication>
#include <QDir>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonObject>
#include <QSaveFile>
#include <QStandardPaths>
#include <QVariantMap>
#include <memory>

namespace {

QString formatDuration(double seconds) {
    const int total = qMax(0, static_cast<int>(seconds));
    const int mins = total / 60;
    const int secs = total % 60;
    return QStringLiteral("%1:%2").arg(mins, 2, 10, QChar('0')).arg(secs, 2, 10, QChar('0'));
}

QString tagStateLabel(const QString &state) {
    if (state == QLatin1String("tagged"))
        return QStringLiteral("[TAGGED]");
    if (state == QLatin1String("partial"))
        return QStringLiteral("[PARTIAL]");
    return QStringLiteral("[UNTAGGED]");
}

} // namespace

Backend::Backend(QObject *parent)
    : QObject(parent),
      m_coreBinary(resolveCoreBinary()),
      m_downloadDest(QDir::home().filePath(QStringLiteral("Music"))) {}

QString Backend::resolveCoreBinary() const {
    const QString envBin = qEnvironmentVariable("CHEVELLE_CORE_BIN");
    if (!envBin.isEmpty() && QFileInfo::exists(envBin))
        return envBin;

    const QString appDir = QCoreApplication::applicationDirPath();
    const QStringList localCandidates = {
        QDir(appDir).filePath(QStringLiteral("../../target/release/chevelle")),
        QDir(appDir).filePath(QStringLiteral("../../target/debug/chevelle")),
        QDir(appDir).filePath(QStringLiteral("../target/release/chevelle")),
        QDir(appDir).filePath(QStringLiteral("../target/debug/chevelle")),
    };
    for (const QString &candidate : localCandidates) {
        const QFileInfo info(candidate);
        if (info.exists() && info.isExecutable())
            return info.canonicalFilePath();
    }

    const QString inPath = QStandardPaths::findExecutable(QStringLiteral("chevelle"));
    if (!inPath.isEmpty())
        return inPath;

    return QStringLiteral("chevelle");
}

QString Backend::primaryDrive() const {
    if (m_drives.isEmpty())
        return {};
    return m_drives.first().toMap().value(QStringLiteral("device")).toString();
}

void Backend::runCoreJson(const QStringList &args,
                          std::function<void(const QJsonDocument &, const QString &)> onDone) {
    auto *proc = new QProcess(this);
    auto locker = std::make_shared<QEventLoopLocker>();
    ++m_runningJobs;
    emit stateChanged();

    connect(proc, &QProcess::finished, this,
            [this, proc, locker, onDone = std::move(onDone)](int exitCode, QProcess::ExitStatus status) mutable {
                --m_runningJobs;
                const QByteArray out = proc->readAllStandardOutput();
                const QByteArray err = proc->readAllStandardError();
                proc->deleteLater();

                if (status != QProcess::NormalExit || exitCode != 0) {
                    const QString errMsg = QString::fromUtf8(err).trimmed();
                    onDone(QJsonDocument(),
                           errMsg.isEmpty() ? QStringLiteral("Core command failed (exit %1)").arg(exitCode) : errMsg);
                } else {
                    QJsonParseError parseError;
                    const QJsonDocument doc = QJsonDocument::fromJson(out, &parseError);
                    if (parseError.error != QJsonParseError::NoError) {
                        onDone(QJsonDocument(), QStringLiteral("Invalid JSON from core: %1").arg(parseError.errorString()));
                    } else {
                        onDone(doc, QString());
                    }
                }
                emit stateChanged();
            });

    connect(proc, &QProcess::errorOccurred, this, [this, proc, locker, onDone](QProcess::ProcessError) mutable {
        if (proc->state() == QProcess::NotRunning && m_runningJobs > 0) {
            --m_runningJobs;
            const QString msg = proc->errorString();
            proc->deleteLater();
            onDone(QJsonDocument(), msg);
            emit stateChanged();
        }
    });

    proc->start(m_coreBinary, args);
}

void Backend::openFolder(const QString &path) {
    const QString cleaned = path.trimmed();
    if (cleaned.isEmpty())
        return;

    m_folderPath = cleaned;
    m_identifyDecision.clear();
    m_identifyReason.clear();
    m_candidates.clear();
    m_tagPreview.clear();
    m_unmatchedFiles.clear();
    m_missingTracks.clear();
    m_coverUrl.clear();
    m_albumTitle.clear();
    m_albumArtist.clear();
    m_albumYear.clear();
    m_planJsonPath.clear();
    m_statusMessage = QStringLiteral("Scanning %1...").arg(cleaned);
    emit stateChanged();

    runCoreJson({QStringLiteral("scan"), cleaned, QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    if (!err.isEmpty()) {
                        m_statusMessage = err;
                        m_tracks.clear();
                        return;
                    }
                    const QJsonObject obj = doc.object();
                    const QJsonArray arr = obj.value(QStringLiteral("tracks")).toArray();
                    QVariantList list;
                    list.reserve(arr.size());
                    for (const QJsonValue &v : arr) {
                        const QJsonObject t = v.toObject();
                        const QJsonObject tags = t.value(QStringLiteral("tags")).toObject();
                        QVariantMap row;
                        row[QStringLiteral("path")] = t.value(QStringLiteral("path")).toString();
                        row[QStringLiteral("filename")] = t.value(QStringLiteral("filename")).toString();
                        row[QStringLiteral("duration")] = formatDuration(t.value(QStringLiteral("duration_seconds")).toDouble());
                        row[QStringLiteral("tagState")] = tagStateLabel(t.value(QStringLiteral("tag_state")).toString());
                        row[QStringLiteral("title")] = tags.value(QStringLiteral("title")).toString();
                        row[QStringLiteral("artist")] = tags.value(QStringLiteral("artist")).toString();
                        row[QStringLiteral("album")] = tags.value(QStringLiteral("album")).toString();
                        row[QStringLiteral("hasCover")] = tags.value(QStringLiteral("has_cover")).toBool();
                        list.append(row);
                    }
                    m_tracks = list;
                    m_statusMessage = QStringLiteral("Loaded %1 track(s)").arg(m_tracks.size());
                    planDiscs();
                });
}

void Backend::planDiscs() {
    if (m_folderPath.isEmpty())
        return;

    runCoreJson({QStringLiteral("plan-discs"), m_folderPath, QStringLiteral("--mode"), m_splitMode,
                 QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    if (!err.isEmpty()) {
                        m_statusMessage = err;
                        m_discs.clear();
                        return;
                    }
                    const QJsonArray arr = doc.object().value(QStringLiteral("discs")).toArray();
                    QVariantList list;
                    list.reserve(arr.size());
                    for (const QJsonValue &v : arr) {
                        const QJsonObject d = v.toObject();
                        QVariantMap disc;
                        disc[QStringLiteral("id")] = d.value(QStringLiteral("id")).toInt();
                        disc[QStringLiteral("totalFormatted")] = d.value(QStringLiteral("total_formatted")).toString();
                        disc[QStringLiteral("overflow")] = d.value(QStringLiteral("overflow")).toBool();
                        disc[QStringLiteral("nearLimit")] = d.value(QStringLiteral("near_limit")).toBool();
                        QVariantList tracks;
                        for (const QJsonValue &tv : d.value(QStringLiteral("tracks")).toArray()) {
                            const QJsonObject to = tv.toObject();
                            QVariantMap tm;
                            tm[QStringLiteral("title")] = to.value(QStringLiteral("display_title")).toString();
                            tm[QStringLiteral("duration")] = to.value(QStringLiteral("duration_formatted")).toString();
                            tracks.append(tm);
                        }
                        disc[QStringLiteral("tracks")] = tracks;
                        disc[QStringLiteral("trackCount")] = tracks.size();
                        list.append(disc);
                    }
                    m_discs = list;
                });
}

void Backend::refreshDrives() {
    runCoreJson({QStringLiteral("drives"), QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    if (!err.isEmpty()) {
                        m_drives.clear();
                        return;
                    }
                    const QJsonArray arr = doc.object().value(QStringLiteral("drives")).toArray();
                    QVariantList list;
                    for (const QJsonValue &v : arr) {
                        const QJsonObject d = v.toObject();
                        QVariantMap row;
                        row[QStringLiteral("device")] = d.value(QStringLiteral("device")).toString();
                        row[QStringLiteral("description")] = d.value(QStringLiteral("description")).toString();
                        list.append(row);
                    }
                    m_drives = list;
                });
}

void Backend::identifyCollection() {
    if (m_folderPath.isEmpty())
        return;

    m_statusMessage = QStringLiteral("Identifying collection...");
    emit stateChanged();

    runCoreJson({QStringLiteral("identify"), m_folderPath, QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) { handleIdentifyResult(doc, err); });
}

void Backend::chooseCandidate(const QString &releaseMbid) {
    if (m_folderPath.isEmpty() || releaseMbid.isEmpty())
        return;

    m_statusMessage = QStringLiteral("Unifying against selected release...");
    emit stateChanged();

    runCoreJson({QStringLiteral("identify"), m_folderPath, QStringLiteral("--release-mbid"), releaseMbid,
                 QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) { handleIdentifyResult(doc, err); });
}

void Backend::handleIdentifyResult(const QJsonDocument &doc, const QString &err) {
    if (!err.isEmpty()) {
        m_statusMessage = err;
        return;
    }

    const QJsonObject root = doc.object();
    const QJsonObject decision = root.value(QStringLiteral("decision")).toObject();
    m_identifyDecision = decision.value(QStringLiteral("decision")).toString();
    m_identifyReason = decision.value(QStringLiteral("reason")).toString();

    m_candidates.clear();
    const auto appendCandidate = [this](const QJsonObject &scored) {
        const QJsonObject c = scored.value(QStringLiteral("candidate")).toObject();
        QVariantMap row;
        row[QStringLiteral("releaseMbid")] = c.value(QStringLiteral("release_mbid")).toString();
        row[QStringLiteral("title")] = c.value(QStringLiteral("title")).toString();
        row[QStringLiteral("artist")] = c.value(QStringLiteral("album_artist")).toString();
        row[QStringLiteral("date")] = c.value(QStringLiteral("date")).toString();
        row[QStringLiteral("status")] = c.value(QStringLiteral("status")).toString();
        row[QStringLiteral("score")] = scored.value(QStringLiteral("score")).toInt();
        m_candidates.append(row);
    };

    if (m_identifyDecision == QLatin1String("ambiguous")) {
        for (const QJsonValue &v : decision.value(QStringLiteral("candidates")).toArray())
            appendCandidate(v.toObject());
    } else if (m_identifyDecision == QLatin1String("selected")) {
        appendCandidate(decision.value(QStringLiteral("chosen")).toObject());
        for (const QJsonValue &v : decision.value(QStringLiteral("alternatives")).toArray())
            appendCandidate(v.toObject());
    }

    m_tagPreview.clear();
    m_unmatchedFiles.clear();
    m_missingTracks.clear();
    m_coverUrl.clear();
    m_albumTitle.clear();
    m_albumArtist.clear();
    m_albumYear.clear();
    m_planJsonPath.clear();

    const QJsonValue planVal = root.value(QStringLiteral("plan"));
    if (planVal.isObject()) {
        const QJsonObject plan = planVal.toObject();
        m_albumTitle = plan.value(QStringLiteral("album_title")).toString();
        m_albumArtist = plan.value(QStringLiteral("album_artist")).toString();
        const int yr = plan.value(QStringLiteral("year")).toInt();
        m_albumYear = yr > 0 ? QString::number(yr) : QString();
        m_coverUrl = plan.value(QStringLiteral("cover_art_url")).toString();

        for (const QJsonValue &v : plan.value(QStringLiteral("file_plans")).toArray()) {
            const QJsonObject fp = v.toObject();
            const QJsonObject before = fp.value(QStringLiteral("before")).toObject();
            const QJsonObject after = fp.value(QStringLiteral("after")).toObject();
            QVariantMap row;
            row[QStringLiteral("file")] = QFileInfo(fp.value(QStringLiteral("path")).toString()).fileName();
            row[QStringLiteral("beforeTitle")] = before.value(QStringLiteral("title")).toString();
            row[QStringLiteral("afterTitle")] = after.value(QStringLiteral("title")).toString();
            row[QStringLiteral("beforeAlbum")] = before.value(QStringLiteral("album")).toString();
            row[QStringLiteral("afterAlbum")] = after.value(QStringLiteral("album")).toString();
            row[QStringLiteral("trackNum")] = QStringLiteral("%1/%2")
                                                  .arg(after.value(QStringLiteral("track_number")).toInt())
                                                  .arg(after.value(QStringLiteral("track_total")).toInt());
            m_tagPreview.append(row);
        }

        for (const QJsonValue &v : plan.value(QStringLiteral("unmatched_files")).toArray())
            m_unmatchedFiles.append(QFileInfo(v.toString()).fileName());

        for (const QJsonValue &v : plan.value(QStringLiteral("missing_tracks")).toArray()) {
            const QJsonObject mt = v.toObject();
            m_missingTracks.append(QStringLiteral("%1. %2")
                                       .arg(mt.value(QStringLiteral("track_number")).toInt())
                                       .arg(mt.value(QStringLiteral("title")).toString()));
        }

        if (m_tempDir.isValid()) {
            const QString planPath = m_tempDir.filePath(QStringLiteral("album_plan.json"));
            QSaveFile file(planPath);
            file.setDirectWriteFallback(false);
            if (file.open(QIODevice::WriteOnly)) {
                file.write(QJsonDocument(plan).toJson(QJsonDocument::Indented));
                if (file.commit())
                    m_planJsonPath = planPath;
            }
        }
    }

    const QJsonArray warnings = root.value(QStringLiteral("warnings")).toArray();
    if (!m_identifyReason.isEmpty()) {
        m_statusMessage = m_identifyReason;
    } else if (!warnings.isEmpty()) {
        m_statusMessage = warnings.first().toString();
    } else {
        m_statusMessage = QStringLiteral("Identification finished (%1).").arg(m_identifyDecision);
    }
}

void Backend::applyTags() {
    if (!canApplyTags())
        return;

    m_statusMessage = QStringLiteral("Applying canonical tags...");
    emit stateChanged();

    runCoreJson({QStringLiteral("tag-apply"), QStringLiteral("--plan"), m_planJsonPath,
                 QStringLiteral("--confirm"), QStringLiteral("--fetch-cover"), QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    if (!err.isEmpty()) {
                        m_statusMessage = err;
                        return;
                    }
                    const QJsonObject obj = doc.object();
                    m_lastBackupPath = obj.value(QStringLiteral("backup_path")).toString();
                    m_statusMessage = QStringLiteral("Applied tags to %1 file(s). Backup saved for undo.")
                                          .arg(obj.value(QStringLiteral("applied_files")).toInt());
                    openFolder(m_folderPath);
                });
}

void Backend::undoTags() {
    if (!canUndoTags())
        return;

    m_statusMessage = QStringLiteral("Restoring original tags...");
    emit stateChanged();

    runCoreJson({QStringLiteral("tag-undo"), m_lastBackupPath, QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    if (!err.isEmpty()) {
                        m_statusMessage = err;
                        return;
                    }
                    m_lastBackupPath.clear();
                    m_statusMessage = QStringLiteral("Restored tags on %1 file(s).")
                                          .arg(doc.object().value(QStringLiteral("restored_files")).toInt());
                    openFolder(m_folderPath);
                });
}

void Backend::toggleSplitMode() {
    m_splitMode = (m_splitMode == QLatin1String("sequential")) ? QStringLiteral("fill-gaps")
                                                               : QStringLiteral("sequential");
    emit stateChanged();
    planDiscs();
}

void Backend::probeDownload(const QString &url) {
    const QString cleaned = url.trimmed();
    if (cleaned.isEmpty())
        return;

    m_downloadError.clear();
    m_downloadDoneDir.clear();
    m_downloadItems.clear();
    m_downloadTitle.clear();
    m_statusMessage = QStringLiteral("Inspecting URL with yt-dlp...");
    emit stateChanged();

    runCoreJson({QStringLiteral("download-probe"), cleaned, QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    if (!err.isEmpty()) {
                        m_downloadError = err;
                        m_statusMessage = err;
                        return;
                    }
                    const QJsonObject obj = doc.object();
                    m_downloadTitle = obj.value(QStringLiteral("title")).toString();
                    QVariantList items;
                    for (const QJsonValue &v : obj.value(QStringLiteral("items")).toArray()) {
                        const QJsonObject it = v.toObject();
                        QVariantMap row;
                        row[QStringLiteral("index")] = it.value(QStringLiteral("index")).toInt();
                        row[QStringLiteral("title")] = it.value(QStringLiteral("title")).toString();
                        const QJsonValue dur = it.value(QStringLiteral("duration_seconds"));
                        row[QStringLiteral("duration")] =
                            dur.isDouble() ? formatDuration(dur.toDouble()) : QStringLiteral("--:--");
                        row[QStringLiteral("selected")] = true;
                        items.append(row);
                    }
                    m_downloadItems = items;
                    m_statusMessage = QStringLiteral("Found %1 item(s) in %2")
                                          .arg(m_downloadItems.size())
                                          .arg(m_downloadTitle);
                });
}

void Backend::toggleDownloadItem(int index) {
    for (int i = 0; i < m_downloadItems.size(); ++i) {
        QVariantMap row = m_downloadItems[i].toMap();
        if (row.value(QStringLiteral("index")).toInt() == index) {
            row[QStringLiteral("selected")] = !row.value(QStringLiteral("selected")).toBool();
            m_downloadItems[i] = row;
            emit stateChanged();
            return;
        }
    }
}

void Backend::cycleDownloadFormat() {
    static const QStringList formats = {
        QStringLiteral("flac"), QStringLiteral("mp3"), QStringLiteral("opus"),
        QStringLiteral("m4a"), QStringLiteral("wav")
    };
    const int idx = formats.indexOf(m_downloadFormat);
    m_downloadFormat = formats[(idx + 1) % formats.size()];
    emit stateChanged();
}

void Backend::startDownload(const QString &url, const QString &destDir) {
    const QString cleaned = url.trimmed();
    if (cleaned.isEmpty())
        return;

    const QString targetDir = destDir.trimmed().isEmpty() ? m_downloadDest : destDir.trimmed();
    m_downloadDest = targetDir;
    m_downloadError.clear();
    m_downloadDoneDir.clear();

    QStringList args = {
        QStringLiteral("download"), cleaned,
        QStringLiteral("--dest"), targetDir,
        QStringLiteral("--format"), m_downloadFormat,
        QStringLiteral("--skip-existing"),
        QStringLiteral("--json")
    };

    if (!m_downloadItems.isEmpty()) {
        QStringList selected;
        for (const QVariant &v : m_downloadItems) {
            const QVariantMap row = v.toMap();
            if (row.value(QStringLiteral("selected")).toBool())
                selected.append(QString::number(row.value(QStringLiteral("index")).toInt()));
        }
        if (selected.isEmpty()) {
            m_downloadError = QStringLiteral("Select at least one track before downloading.");
            m_statusMessage = m_downloadError;
            emit stateChanged();
            return;
        }
        args << QStringLiteral("--items") << selected.join(QChar(','));
    }

    m_statusMessage = QStringLiteral("Downloading audio (%1)...").arg(m_downloadFormat);
    emit stateChanged();

    runCoreJson(args, [this, targetDir](const QJsonDocument &doc, const QString &err) {
        if (!err.isEmpty()) {
            m_downloadError = err;
            m_statusMessage = err;
            return;
        }
        const QJsonObject obj = doc.object();
        const QString outDir = obj.value(QStringLiteral("dest_dir")).toString(targetDir);
        const int count = obj.value(QStringLiteral("downloaded_files")).toArray().size();
        m_downloadDoneDir = outDir;
        m_statusMessage = QStringLiteral("Downloaded %1 file(s) to %2").arg(count).arg(outDir);
    });
}

void Backend::openDownloadedInCollection() {
    if (!m_downloadDoneDir.isEmpty())
        openFolder(m_downloadDoneDir);
}
