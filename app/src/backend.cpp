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

QString formatItemStatus(const QString &status, double pct) {
    if (status == QLatin1String("downloading"))
        return QStringLiteral("%1%").arg(qRound(pct));
    if (status == QLatin1String("completed"))
        return QStringLiteral("Done");
    if (status == QLatin1String("skipped"))
        return QStringLiteral("Skipped");
    if (status == QLatin1String("error"))
        return QStringLiteral("Error");
    return QStringLiteral("Queued");
}

} // namespace

Backend::Backend(QObject *parent)
    : QObject(parent),
      m_coreBinary(resolveCoreBinary()),
      m_folderPicker(new PortalFolderPicker(this)),
      m_hasFfmpeg(!QStandardPaths::findExecutable(QStringLiteral("ffmpeg")).isEmpty()),
      m_hasWodim(!QStandardPaths::findExecutable(QStringLiteral("wodim")).isEmpty()),
      m_hasFpcalc(!QStandardPaths::findExecutable(QStringLiteral("fpcalc")).isEmpty()),
      m_hasYtDlp(!QStandardPaths::findExecutable(QStringLiteral("yt-dlp")).isEmpty()),
      m_downloadDest(QDir::home().filePath(QStringLiteral("Music"))) {}

Backend::~Backend() {
    shutdownProcesses();
}

void Backend::trackProcess(QProcess *proc) {
    m_activeProcesses.append(proc);
    connect(proc, &QObject::destroyed, this, [this, proc] { m_activeProcesses.removeAll(proc); });
}

void Backend::shutdownProcesses() {
    const auto procs = m_activeProcesses;
    for (const QPointer<QProcess> &proc : procs) {
        if (!proc || proc->state() == QProcess::NotRunning)
            continue;
        proc->terminate();
        if (!proc->waitForFinished(300)) {
            proc->kill();
            proc->waitForFinished(300);
        }
    }
    m_activeProcesses.clear();
    m_downloadProcess.clear();
    m_downloadActive = false;
}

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

bool Backend::allDiscsExpanded() const {
    if (m_discs.isEmpty())
        return false;
    for (const QVariant &v : m_discs) {
        if (!v.toMap().value(QStringLiteral("expanded")).toBool())
            return false;
    }
    return true;
}

int Backend::downloadSelectedCount() const {
    int count = 0;
    for (const QVariant &v : m_downloadItems) {
        if (v.toMap().value(QStringLiteral("selected")).toBool())
            ++count;
    }
    return count;
}

bool Backend::allDownloadItemsSelected() const {
    return !m_downloadItems.isEmpty() && downloadSelectedCount() == m_downloadItems.size();
}

void Backend::runCoreJson(const QStringList &args,
                          std::function<void(const QJsonDocument &, const QString &)> onDone) {
    auto *proc = new QProcess(this);
    trackProcess(proc);
    ++m_runningJobs;
    emit stateChanged();

    connect(proc, &QProcess::finished, this,
            [this, proc, onDone = std::move(onDone)](int exitCode, QProcess::ExitStatus status) mutable {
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

    connect(proc, &QProcess::errorOccurred, this, [this, proc, onDone](QProcess::ProcessError) mutable {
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
    m_identifyWarnings.clear();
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
                    planUsb();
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
                        int trackIdx = 0;
                        for (const QJsonValue &tv : d.value(QStringLiteral("tracks")).toArray()) {
                            ++trackIdx;
                            const QJsonObject to = tv.toObject();
                            QVariantMap tm;
                            tm[QStringLiteral("num")] = trackIdx;
                            tm[QStringLiteral("title")] = to.value(QStringLiteral("display_title")).toString();
                            tm[QStringLiteral("artist")] = to.value(QStringLiteral("artist")).toString();
                            tm[QStringLiteral("duration")] = to.value(QStringLiteral("duration_formatted")).toString();
                            tracks.append(tm);
                        }
                        disc[QStringLiteral("tracks")] = tracks;
                        disc[QStringLiteral("trackCount")] = tracks.size();
                        disc[QStringLiteral("expanded")] = true;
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

static QString cleanHumanMessage(const QString &msg) {
    QString s = msg.trimmed();
    static const QString prefix = QStringLiteral("Invalid argument: ");
    if (s.startsWith(prefix))
        s = s.mid(prefix.size()).trimmed();
    return s;
}

bool Backend::previewingCandidate() const {
    return m_albumTitle.isEmpty() && m_focusedCandidateIndex >= 0 && m_focusedCandidateIndex < m_candidates.size();
}

QString Backend::activeCoverUrl() const {
    if (!m_coverUrl.isEmpty())
        return m_coverUrl;
    if (m_focusedCandidateIndex >= 0 && m_focusedCandidateIndex < m_candidates.size())
        return m_candidates[m_focusedCandidateIndex].toMap().value(QStringLiteral("coverUrl")).toString();
    return {};
}

QString Backend::activeMusicBrainzUrl() const {
    if (!m_musicBrainzUrl.isEmpty())
        return m_musicBrainzUrl;
    if (m_focusedCandidateIndex >= 0 && m_focusedCandidateIndex < m_candidates.size())
        return m_candidates[m_focusedCandidateIndex].toMap().value(QStringLiteral("musicbrainzUrl")).toString();
    return {};
}

QString Backend::activeAlbumTitle() const {
    if (!m_albumTitle.isEmpty())
        return m_albumTitle;
    if (m_focusedCandidateIndex >= 0 && m_focusedCandidateIndex < m_candidates.size())
        return m_candidates[m_focusedCandidateIndex].toMap().value(QStringLiteral("title")).toString();
    return {};
}

QString Backend::activeAlbumArtist() const {
    if (!m_albumArtist.isEmpty())
        return m_albumArtist;
    if (m_focusedCandidateIndex >= 0 && m_focusedCandidateIndex < m_candidates.size())
        return m_candidates[m_focusedCandidateIndex].toMap().value(QStringLiteral("artist")).toString();
    return {};
}

QString Backend::activeAlbumYear() const {
    if (!m_albumYear.isEmpty())
        return m_albumYear;
    if (m_focusedCandidateIndex >= 0 && m_focusedCandidateIndex < m_candidates.size())
        return m_candidates[m_focusedCandidateIndex].toMap().value(QStringLiteral("date")).toString();
    return {};
}

QString Backend::activeAlbumMeta() const {
    if (!m_albumMeta.isEmpty())
        return m_albumMeta;
    if (m_focusedCandidateIndex >= 0 && m_focusedCandidateIndex < m_candidates.size())
        return m_candidates[m_focusedCandidateIndex].toMap().value(QStringLiteral("metaSummary")).toString();
    return {};
}

void Backend::focusCandidate(int index) {
    if (index < 0 || index >= m_candidates.size())
        return;
    if (m_focusedCandidateIndex != index) {
        m_focusedCandidateIndex = index;
        emit stateChanged();
    }
}

void Backend::identifyCollection() {
    if (m_folderPath.isEmpty())
        return;

    m_identifyActive = true;
    m_taggingStage = (m_hasFpcalc && hasAcoustIdKey())
                         ? QStringLiteral("Generating fingerprint & querying AcoustID…")
                         : QStringLiteral("Searching MusicBrainz by text…");
    m_statusMessage = m_taggingStage;
    emit stateChanged();

    runCoreJson({QStringLiteral("identify"), m_folderPath, QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) { handleIdentifyResult(doc, err); });
}

void Backend::chooseCandidate(const QString &releaseMbid) {
    if (m_folderPath.isEmpty() || releaseMbid.isEmpty())
        return;

    m_identifyActive = true;
    m_taggingStage = QStringLiteral("Fetching MusicBrainz release details…");
    m_statusMessage = m_taggingStage;
    emit stateChanged();

    runCoreJson({QStringLiteral("identify"), m_folderPath, QStringLiteral("--release-mbid"), releaseMbid,
                 QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) { handleIdentifyResult(doc, err); });
}

void Backend::handleIdentifyResult(const QJsonDocument &doc, const QString &err) {
    m_identifyActive = false;
    m_taggingStage.clear();

    if (!err.isEmpty()) {
        m_statusMessage = cleanHumanMessage(err);
        return;
    }

    const QJsonObject root = doc.object();
    const QJsonObject decision = root.value(QStringLiteral("decision")).toObject();
    m_identifyDecision = decision.value(QStringLiteral("decision")).toString();
    m_identifyReason = cleanHumanMessage(decision.value(QStringLiteral("reason")).toString());

    m_candidates.clear();
    m_focusedCandidateIndex = -1;
    const auto appendCandidate = [this](const QJsonObject &scored) {
        const QJsonObject c = scored.value(QStringLiteral("candidate")).toObject();
        const QString mbid = c.value(QStringLiteral("release_mbid")).toString();
        const QString title = c.value(QStringLiteral("title")).toString();
        const QString artist = c.value(QStringLiteral("album_artist")).toString();
        const QString date = c.value(QStringLiteral("date")).toString();
        const QString country = c.value(QStringLiteral("country")).toString();
        const QString status = c.value(QStringLiteral("status")).toString();
        const QString primaryType = c.value(QStringLiteral("primary_type")).toString();
        const int discCount = qMax(1, c.value(QStringLiteral("disc_count")).toInt(1));
        int trackCount = scored.value(QStringLiteral("track_count")).toInt(-1);
        if (trackCount < 0)
            trackCount = c.value(QStringLiteral("tracks")).toArray().size();

        QString coverUrl = scored.value(QStringLiteral("cover_url")).toString();
        if (coverUrl.isEmpty() && !mbid.isEmpty())
            coverUrl = QStringLiteral("https://coverartarchive.org/release/%1/front-500").arg(mbid);

        QString mbUrl = scored.value(QStringLiteral("musicbrainz_url")).toString();
        if (mbUrl.isEmpty() && !mbid.isEmpty())
            mbUrl = QStringLiteral("https://musicbrainz.org/release/%1").arg(mbid);

        QStringList sampleTracks;
        const QJsonArray stArr = scored.value(QStringLiteral("sample_tracks")).toArray();
        for (const QJsonValue &sv : stArr) {
            const QString s = sv.toString().trimmed();
            if (!s.isEmpty())
                sampleTracks.append(s);
        }
        if (sampleTracks.isEmpty()) {
            const QJsonArray trArr = c.value(QStringLiteral("tracks")).toArray();
            for (int i = 0; i < qMin(6, trArr.size()); ++i) {
                const QJsonObject t = trArr[i].toObject();
                sampleTracks.append(QStringLiteral("%1. %2")
                                        .arg(t.value(QStringLiteral("track_number")).toInt(i + 1), 2, 10, QChar('0'))
                                        .arg(t.value(QStringLiteral("title")).toString()));
            }
        }

        QStringList metaParts;
        if (!primaryType.isEmpty())
            metaParts.append(primaryType);
        if (!status.isEmpty())
            metaParts.append(status);
        if (trackCount > 0)
            metaParts.append(QStringLiteral("%1 tracks").arg(trackCount));
        if (discCount > 1)
            metaParts.append(QStringLiteral("%1 discs").arg(discCount));
        if (!country.isEmpty())
            metaParts.append(country);

        QVariantMap row;
        row[QStringLiteral("releaseMbid")] = mbid;
        row[QStringLiteral("title")] = title;
        row[QStringLiteral("artist")] = artist;
        row[QStringLiteral("date")] = date;
        row[QStringLiteral("country")] = country;
        row[QStringLiteral("status")] = status;
        row[QStringLiteral("primaryType")] = primaryType;
        row[QStringLiteral("trackCount")] = trackCount;
        row[QStringLiteral("discCount")] = discCount;
        row[QStringLiteral("score")] = scored.value(QStringLiteral("score")).toInt();
        row[QStringLiteral("coverUrl")] = coverUrl;
        row[QStringLiteral("musicbrainzUrl")] = mbUrl;
        row[QStringLiteral("sampleTracks")] = sampleTracks;
        row[QStringLiteral("sampleTracksText")] = sampleTracks.mid(0, 4).join(QStringLiteral("  ·  "));
        row[QStringLiteral("metaSummary")] = metaParts.join(QStringLiteral(" · "));
        m_candidates.append(row);
    };

    if (m_identifyDecision == QLatin1String("ambiguous")) {
        for (const QJsonValue &v : decision.value(QStringLiteral("candidates")).toArray())
            appendCandidate(v.toObject());
        if (!m_candidates.isEmpty())
            m_focusedCandidateIndex = 0;
    } else if (m_identifyDecision == QLatin1String("selected")) {
        appendCandidate(decision.value(QStringLiteral("chosen")).toObject());
        for (const QJsonValue &v : decision.value(QStringLiteral("alternatives")).toArray())
            appendCandidate(v.toObject());
        if (!m_candidates.isEmpty())
            m_focusedCandidateIndex = 0;
    }

    m_tagPreview.clear();
    m_unmatchedFiles.clear();
    m_missingTracks.clear();
    m_coverUrl.clear();
    m_musicBrainzUrl.clear();
    m_albumTitle.clear();
    m_albumArtist.clear();
    m_albumYear.clear();
    m_albumMeta.clear();
    m_planJsonPath.clear();

    const QJsonValue planVal = root.value(QStringLiteral("plan"));
    if (planVal.isObject()) {
        const QJsonObject plan = planVal.toObject();
        m_albumTitle = plan.value(QStringLiteral("album_title")).toString();
        m_albumArtist = plan.value(QStringLiteral("album_artist")).toString();
        const int yr = plan.value(QStringLiteral("year")).toInt();
        m_albumYear = yr > 0 ? QString::number(yr) : QString();
        m_coverUrl = plan.value(QStringLiteral("cover_art_url")).toString();
        m_musicBrainzUrl = plan.value(QStringLiteral("musicbrainz_url")).toString();
        if (m_musicBrainzUrl.isEmpty()) {
            const QString rmbid = plan.value(QStringLiteral("release_mbid")).toString();
            if (!rmbid.isEmpty())
                m_musicBrainzUrl = QStringLiteral("https://musicbrainz.org/release/%1").arg(rmbid);
        }
        if (!m_candidates.isEmpty())
            m_albumMeta = m_candidates.first().toMap().value(QStringLiteral("metaSummary")).toString();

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
    m_identifyWarnings.clear();
    for (const QJsonValue &w : warnings) {
        const QString s = cleanHumanMessage(w.toString());
        if (!s.isEmpty())
            m_identifyWarnings.append(s);
    }
    if (!m_identifyReason.isEmpty()) {
        m_statusMessage = m_identifyReason;
    } else if (!m_identifyWarnings.isEmpty()) {
        m_statusMessage = m_identifyWarnings.first();
    } else {
        m_statusMessage = QStringLiteral("Identification finished (%1).").arg(m_identifyDecision);
    }
}

void Backend::applyTags() {
    if (!canApplyTags())
        return;

    m_applyTagsActive = true;
    m_taggingStage = QStringLiteral("Writing canonical tags & fetching cover art…");
    m_statusMessage = m_taggingStage;
    emit stateChanged();

    runCoreJson({QStringLiteral("tag-apply"), QStringLiteral("--plan"), m_planJsonPath,
                 QStringLiteral("--confirm"), QStringLiteral("--fetch-cover"), QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    m_applyTagsActive = false;
                    m_taggingStage.clear();
                    if (!err.isEmpty()) {
                        m_statusMessage = cleanHumanMessage(err);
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

    m_applyTagsActive = true;
    m_taggingStage = QStringLiteral("Restoring original tags from backup…");
    m_statusMessage = m_taggingStage;
    emit stateChanged();

    runCoreJson({QStringLiteral("tag-undo"), m_lastBackupPath, QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    m_applyTagsActive = false;
                    m_taggingStage.clear();
                    if (!err.isEmpty()) {
                        m_statusMessage = cleanHumanMessage(err);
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

void Backend::toggleDiscExpanded(int discId) {
    for (int i = 0; i < m_discs.size(); ++i) {
        QVariantMap d = m_discs[i].toMap();
        if (d.value(QStringLiteral("id")).toInt() == discId) {
            d[QStringLiteral("expanded")] = !d.value(QStringLiteral("expanded")).toBool();
            m_discs[i] = d;
            emit stateChanged();
            return;
        }
    }
}

void Backend::setAllDiscsExpanded(bool expanded) {
    for (int i = 0; i < m_discs.size(); ++i) {
        QVariantMap d = m_discs[i].toMap();
        d[QStringLiteral("expanded")] = expanded;
        m_discs[i] = d;
    }
    emit stateChanged();
}

void Backend::probeDownload(const QString &url, const QString &destDir) {
    const QString cleaned = url.trimmed();
    if (cleaned.isEmpty())
        return;

    const QString targetDir = destDir.trimmed().isEmpty() ? m_downloadDest : destDir.trimmed();
    m_downloadDest = targetDir;
    m_downloadError.clear();
    m_downloadDoneDir.clear();
    m_downloadItems.clear();
    m_downloadTitle.clear();
    m_downloadIsPlaylist = false;
    m_downloadOverallPercent = 0.0;
    m_downloadCurrentItem = 0;
    m_downloadTotalItems = 0;
    m_downloadSpeed.clear();
    m_downloadEta.clear();
    m_statusMessage = QStringLiteral("Loading playlist metadata via yt-dlp...");
    emit stateChanged();

    QStringList probeArgs = {
        QStringLiteral("download-probe"), cleaned,
        QStringLiteral("--dest"), targetDir,
        QStringLiteral("--json")
    };
    if (!m_createPlaylistSubfolder)
        probeArgs << QStringLiteral("--no-playlist-subfolder");

    runCoreJson(probeArgs,
                [this](const QJsonDocument &doc, const QString &err) {
                    if (!err.isEmpty()) {
                        m_downloadError = err;
                        m_statusMessage = err;
                        return;
                    }
                    const QJsonObject obj = doc.object();
                    m_downloadTitle = obj.value(QStringLiteral("title")).toString();
                    m_downloadIsPlaylist = obj.value(QStringLiteral("is_playlist")).toBool();
                    QVariantList items;
                    int alreadyCount = 0;
                    for (const QJsonValue &v : obj.value(QStringLiteral("items")).toArray()) {
                        const QJsonObject it = v.toObject();
                        const bool already = it.value(QStringLiteral("already_downloaded")).toBool();
                        if (already)
                            ++alreadyCount;
                        QVariantMap row;
                        row[QStringLiteral("index")] = it.value(QStringLiteral("index")).toInt();
                        row[QStringLiteral("title")] = it.value(QStringLiteral("title")).toString();
                        const QJsonValue dur = it.value(QStringLiteral("duration_seconds"));
                        row[QStringLiteral("duration")] =
                            dur.isDouble() ? formatDuration(dur.toDouble()) : QStringLiteral("--:--");
                        row[QStringLiteral("alreadyDownloaded")] = already;
                        row[QStringLiteral("selected")] = !already;
                        row[QStringLiteral("progress")] = already ? 100.0 : 0.0;
                        row[QStringLiteral("status")] = already ? QStringLiteral("skipped") : QStringLiteral("queued");
                        row[QStringLiteral("statusLabel")] = already ? QStringLiteral("Downloaded") : QStringLiteral("Queued");
                        items.append(row);
                    }
                    m_downloadItems = items;
                    m_downloadTotalItems = items.size();
                    if (alreadyCount > 0) {
                        m_statusMessage = QStringLiteral("Loaded %1 track(s) (%2 already downloaded) from %3")
                                              .arg(m_downloadItems.size())
                                              .arg(alreadyCount)
                                              .arg(m_downloadTitle);
                    } else {
                        m_statusMessage = QStringLiteral("Loaded %1 track(s) from %2")
                                              .arg(m_downloadItems.size())
                                              .arg(m_downloadTitle);
                    }
                });
}

void Backend::toggleDownloadItem(int index) {
    if (m_downloadActive)
        return;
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

void Backend::selectAllDownloadItems(bool selected) {
    if (m_downloadActive)
        return;
    for (int i = 0; i < m_downloadItems.size(); ++i) {
        QVariantMap row = m_downloadItems[i].toMap();
        row[QStringLiteral("selected")] = selected;
        m_downloadItems[i] = row;
    }
    emit stateChanged();
}

void Backend::cycleDownloadFormat() {
    static const QStringList formats = {
        QStringLiteral("mp3"), QStringLiteral("flac"), QStringLiteral("opus"),
        QStringLiteral("m4a"), QStringLiteral("wav")
    };
    const int idx = formats.indexOf(m_downloadFormat);
    m_downloadFormat = formats[(idx + 1) % formats.size()];
    emit stateChanged();
}

void Backend::toggleForceRedownload() {
    m_forceRedownload = !m_forceRedownload;
    emit stateChanged();
}

void Backend::togglePlaylistSubfolder() {
    m_createPlaylistSubfolder = !m_createPlaylistSubfolder;
    emit stateChanged();
}

void Backend::handleDownloadProgressEvent(const QJsonObject &obj) {
    const QString type = obj.value(QStringLiteral("type")).toString();
    if (type == QLatin1String("summary")) {
        const QString outDir = obj.value(QStringLiteral("dest_dir")).toString(m_downloadDest);
        const int count = obj.value(QStringLiteral("downloaded_files")).toArray().size();
        m_downloadOverallPercent = 100.0;
        m_downloadDoneDir = outDir;
        m_statusMessage = QStringLiteral("Downloaded %1 file(s) to %2").arg(count).arg(outDir);
        emit stateChanged();
        return;
    }

    if (type == QLatin1String("progress")) {
        m_downloadCurrentItem = obj.value(QStringLiteral("item_index")).toInt(m_downloadCurrentItem);
        m_downloadTotalItems = obj.value(QStringLiteral("total_items")).toInt(m_downloadTotalItems);
        const double overall = obj.value(QStringLiteral("overall_percent")).toDouble(-1.0);
        if (overall >= 0.0)
            m_downloadOverallPercent = overall;
        const QString speed = obj.value(QStringLiteral("speed")).toString();
        if (!speed.isEmpty())
            m_downloadSpeed = speed;
        const QString eta = obj.value(QStringLiteral("eta")).toString();
        if (!eta.isEmpty())
            m_downloadEta = eta;

        const int playlistIdx = obj.value(QStringLiteral("playlist_index")).toInt(m_downloadCurrentItem);
        const QString status = obj.value(QStringLiteral("status")).toString(QStringLiteral("downloading"));
        const double itemPct = obj.value(QStringLiteral("item_percent")).toDouble(0.0);

        for (int i = 0; i < m_downloadItems.size(); ++i) {
            QVariantMap row = m_downloadItems[i].toMap();
            if (row.value(QStringLiteral("index")).toInt() == playlistIdx) {
                row[QStringLiteral("status")] = status;
                row[QStringLiteral("progress")] = (status == QLatin1String("completed") || status == QLatin1String("skipped")) ? 100.0 : itemPct;
                row[QStringLiteral("statusLabel")] = formatItemStatus(status, itemPct);
                m_downloadItems[i] = row;
                break;
            }
        }

        const QString err = obj.value(QStringLiteral("error")).toString();
        if (!err.isEmpty())
            m_downloadError = err;

        emit stateChanged();
    }
}

void Backend::startDownload(const QString &url, const QString &destDir) {
    const QString cleaned = url.trimmed();
    if (cleaned.isEmpty() || m_downloadActive)
        return;

    // Enforce probe-first workflow: never download before listing tracks.
    if (m_downloadItems.isEmpty()) {
        m_downloadError = QStringLiteral("Load the playlist first before starting download.");
        m_statusMessage = m_downloadError;
        emit stateChanged();
        return;
    }

    QStringList selected;
    for (int i = 0; i < m_downloadItems.size(); ++i) {
        QVariantMap row = m_downloadItems[i].toMap();
        if (row.value(QStringLiteral("selected")).toBool()) {
            selected.append(QString::number(row.value(QStringLiteral("index")).toInt()));
            row[QStringLiteral("progress")] = 0.0;
            row[QStringLiteral("status")] = QStringLiteral("queued");
            row[QStringLiteral("statusLabel")] = QStringLiteral("Queued");
            m_downloadItems[i] = row;
        }
    }
    if (selected.isEmpty()) {
        m_downloadError = QStringLiteral("Select at least one track before downloading.");
        m_statusMessage = m_downloadError;
        emit stateChanged();
        return;
    }

    const QString targetDir = destDir.trimmed().isEmpty() ? m_downloadDest : destDir.trimmed();
    m_downloadDest = targetDir;
    m_downloadError.clear();
    m_downloadDoneDir.clear();
    m_downloadActive = true;
    m_downloadOverallPercent = 0.0;
    m_downloadCurrentItem = 0;
    m_downloadTotalItems = selected.size();
    m_downloadSpeed.clear();
    m_downloadEta.clear();
    m_downloadStdoutBuf.clear();
    m_statusMessage = QStringLiteral("Downloading %1 track(s) (%2)...").arg(selected.size()).arg(m_downloadFormat);

    auto *proc = new QProcess(this);
    trackProcess(proc);
    m_downloadProcess = proc;
    ++m_runningJobs;
    emit stateChanged();

    connect(proc, &QProcess::readyReadStandardOutput, this, [this, proc] {
        m_downloadStdoutBuf.append(proc->readAllStandardOutput());
        int nl = m_downloadStdoutBuf.indexOf('\n');
        while (nl >= 0) {
            const QByteArray line = m_downloadStdoutBuf.left(nl).trimmed();
            m_downloadStdoutBuf.remove(0, nl + 1);
            if (!line.isEmpty()) {
                const QJsonDocument doc = QJsonDocument::fromJson(line);
                if (doc.isObject())
                    handleDownloadProgressEvent(doc.object());
            }
            nl = m_downloadStdoutBuf.indexOf('\n');
        }
    });

    connect(proc, &QProcess::finished, this, [this, proc, targetDir](int exitCode, QProcess::ExitStatus status) {
        if (!m_downloadStdoutBuf.trimmed().isEmpty()) {
            const QJsonDocument doc = QJsonDocument::fromJson(m_downloadStdoutBuf.trimmed());
            if (doc.isObject())
                handleDownloadProgressEvent(doc.object());
            m_downloadStdoutBuf.clear();
        }
        const QByteArray err = proc->readAllStandardError();
        --m_runningJobs;
        m_downloadActive = false;
        m_downloadProcess.clear();
        proc->deleteLater();

        if (status != QProcess::NormalExit || exitCode != 0) {
            const QString errMsg = QString::fromUtf8(err).trimmed();
            if (!errMsg.isEmpty()) {
                m_downloadError = errMsg;
                m_statusMessage = errMsg;
            } else if (m_downloadError.isEmpty()) {
                m_downloadError = QStringLiteral("Download stopped (exit %1)").arg(exitCode);
                m_statusMessage = m_downloadError;
            }
        } else if (m_downloadDoneDir.isEmpty()) {
            m_downloadOverallPercent = 100.0;
            m_downloadDoneDir = targetDir;
            m_statusMessage = QStringLiteral("Download complete: %1").arg(targetDir);
        }
        emit stateChanged();
    });

    connect(proc, &QProcess::errorOccurred, this, [this, proc](QProcess::ProcessError) {
        if (proc->state() == QProcess::NotRunning && m_downloadActive) {
            --m_runningJobs;
            m_downloadActive = false;
            m_downloadError = proc->errorString();
            m_statusMessage = m_downloadError;
            m_downloadProcess.clear();
            proc->deleteLater();
            emit stateChanged();
        }
    });

    QStringList args = {
        QStringLiteral("download"), cleaned,
        QStringLiteral("--dest"), targetDir,
        QStringLiteral("--format"), m_downloadFormat,
        QStringLiteral("--items"), selected.join(QChar(',')),
        QStringLiteral("--progress-json")
    };
    if (m_forceRedownload)
        args << QStringLiteral("--force-redownload");
    else
        args << QStringLiteral("--skip-existing");
    if (!m_createPlaylistSubfolder)
        args << QStringLiteral("--no-playlist-subfolder");
    else if (m_downloadIsPlaylist && !m_downloadTitle.isEmpty())
        args << QStringLiteral("--playlist-title") << m_downloadTitle;
    proc->start(m_coreBinary, args);
}

void Backend::cancelDownload() {
    if (m_downloadProcess && m_downloadProcess->state() != QProcess::NotRunning) {
        m_statusMessage = QStringLiteral("Cancelling download...");
        emit stateChanged();
        m_downloadProcess->terminate();
        if (!m_downloadProcess->waitForFinished(300))
            m_downloadProcess->kill();
    }
}

void Backend::openDownloadedInCollection() {
    if (!m_downloadDoneDir.isEmpty())
        openFolder(m_downloadDoneDir);
}

void Backend::pickCollectionFolder() {
    if (!m_folderPicker)
        return;
    const QString start = m_folderPath.isEmpty() ? QDir::homePath() : m_folderPath;
    m_folderPicker->pickDirectory(QStringLiteral("Open Audio Folder"), start,
                                  [this](const QString &path, const QString &err) {
                                      if (!err.isEmpty()) {
                                          m_statusMessage = err;
                                          emit stateChanged();
                                          return;
                                      }
                                      if (!path.isEmpty())
                                          openFolder(path);
                                  });
}

void Backend::pickDownloadFolder() {
    if (!m_folderPicker)
        return;
    const QString start = m_downloadDest.isEmpty() ? QDir::homePath() : m_downloadDest;
    m_folderPicker->pickDirectory(QStringLiteral("Choose Download Folder"), start,
                                  [this](const QString &path, const QString &err) {
                                      if (!err.isEmpty()) {
                                          m_statusMessage = err;
                                          emit stateChanged();
                                          return;
                                      }
                                      if (!path.isEmpty()) {
                                          m_downloadDest = path;
                                          m_statusMessage = QStringLiteral("Download folder: %1").arg(path);
                                          emit stateChanged();
                                      }
                                  });
}

void Backend::pickUsbFolder() {
    if (!m_folderPicker)
        return;
    const QString start = m_usbDest.isEmpty() ? QStringLiteral("/run/media") : m_usbDest;
    m_folderPicker->pickDirectory(QStringLiteral("Choose USB Pendrive Folder"), start,
                                  [this](const QString &path, const QString &err) {
                                      if (!err.isEmpty()) {
                                          m_statusMessage = err;
                                          emit stateChanged();
                                          return;
                                      }
                                      if (!path.isEmpty()) {
                                          m_usbDest = path;
                                          m_statusMessage = QStringLiteral("USB folder: %1").arg(path);
                                          emit stateChanged();
                                      }
                                  });
}

void Backend::toggleTargetMedia() {
    m_targetMedia = (m_targetMedia == QLatin1String("cd")) ? QStringLiteral("usb") : QStringLiteral("cd");
    emit stateChanged();
    if (m_targetMedia == QLatin1String("usb"))
        planUsb();
}

void Backend::cycleUsbCapacity() {
    static const QStringList caps = {
        QStringLiteral("4gb"), QStringLiteral("8gb"), QStringLiteral("16gb"),
        QStringLiteral("32gb"), QStringLiteral("unlimited")
    };
    const int idx = caps.indexOf(m_usbCapacity);
    m_usbCapacity = caps[(idx + 1) % caps.size()];
    emit stateChanged();
    planUsb();
}

void Backend::toggleUsbLayout() {
    m_usbLayout = (m_usbLayout == QLatin1String("flat")) ? QStringLiteral("by-album") : QStringLiteral("flat");
    emit stateChanged();
    planUsb();
}

void Backend::planUsb() {
    if (m_folderPath.isEmpty())
        return;

    runCoreJson({QStringLiteral("plan-usb"), m_folderPath, QStringLiteral("--capacity"), m_usbCapacity,
                 QStringLiteral("--layout"), m_usbLayout, QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    if (!err.isEmpty()) {
                        m_statusMessage = err;
                        m_usbEntries.clear();
                        return;
                    }
                    const QJsonObject obj = doc.object();
                    m_usbTotalMb = obj.value(QStringLiteral("total_mb")).toDouble();
                    m_usbFits = obj.value(QStringLiteral("fits")).toBool(true);
                    QVariantList entries;
                    for (const QJsonValue &v : obj.value(QStringLiteral("entries")).toArray()) {
                        const QJsonObject e = v.toObject();
                        QVariantMap row;
                        row[QStringLiteral("dest")] = e.value(QStringLiteral("relative_dest")).toString();
                        row[QStringLiteral("sizeMb")] =
                            QString::number(e.value(QStringLiteral("size_bytes")).toDouble() / (1024.0 * 1024.0), 'f', 1) + QStringLiteral(" MB");
                        entries.append(row);
                    }
                    m_usbEntries = entries;
                });
}

void Backend::exportUsb(const QString &destDir) {
    const QString target = destDir.trimmed();
    if (m_folderPath.isEmpty() || target.isEmpty())
        return;

    m_usbDest = target;
    m_statusMessage = QStringLiteral("Exporting tracks to USB folder %1...").arg(target);
    emit stateChanged();

    runCoreJson({QStringLiteral("export-usb"), m_folderPath, QStringLiteral("--dest"), target,
                 QStringLiteral("--capacity"), m_usbCapacity, QStringLiteral("--layout"), m_usbLayout,
                 QStringLiteral("--confirm"), QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    if (!err.isEmpty()) {
                        m_statusMessage = err;
                        return;
                    }
                    const QJsonObject obj = doc.object();
                    m_statusMessage = QStringLiteral("Exported %1 track(s) to %2")
                                          .arg(obj.value(QStringLiteral("copied_files")).toInt())
                                          .arg(obj.value(QStringLiteral("dest_dir")).toString());
                });
}

void Backend::loadConfig() {
    runCoreJson({QStringLiteral("config-get"), QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    if (!err.isEmpty()) {
                        m_configFeedback = err;
                        return;
                    }
                    const QJsonObject prefs = doc.object().value(QStringLiteral("preferences")).toObject();
                    m_configSourcePath = prefs.value(QStringLiteral("source_path")).toString();
                    const QString dlDir = prefs.value(QStringLiteral("download_dir")).toString();
                    if (!dlDir.isEmpty())
                        m_downloadDest = dlDir;
                    m_configAcoustIdKey = prefs.value(QStringLiteral("acoustid_api_key")).toString();
                    const QString fmt = prefs.value(QStringLiteral("download_format")).toString();
                    if (!fmt.isEmpty())
                        m_downloadFormat = fmt;
                    const QString qual = prefs.value(QStringLiteral("download_quality")).toString();
                    if (!qual.isEmpty())
                        m_configDownloadQuality = qual;
                    if (prefs.contains(QStringLiteral("download_playlist_subfolder")))
                        m_createPlaylistSubfolder = prefs.value(QStringLiteral("download_playlist_subfolder")).toBool(true);
                    if (prefs.contains(QStringLiteral("download_skip_existing")))
                        m_configSkipExisting = prefs.value(QStringLiteral("download_skip_existing")).toBool(true);
                    m_configCookiesBrowser = prefs.value(QStringLiteral("download_cookies_browser")).toString();
                    const QString dev = prefs.value(QStringLiteral("burn_device")).toString();
                    if (!dev.isEmpty())
                        m_configBurnDevice = dev;
                    const int spd = prefs.value(QStringLiteral("burn_speed")).toInt(4);
                    if (spd > 0)
                        m_configBurnSpeed = spd;
                    if (prefs.contains(QStringLiteral("burn_eject")))
                        m_configBurnEject = prefs.value(QStringLiteral("burn_eject")).toBool(true);
                    if (prefs.contains(QStringLiteral("normalize_audio")))
                        m_configNormalizeAudio = prefs.value(QStringLiteral("normalize_audio")).toBool(false);
                    if (prefs.contains(QStringLiteral("cd_text")))
                        m_configCdText = prefs.value(QStringLiteral("cd_text")).toBool(true);
                    if (prefs.contains(QStringLiteral("verify_after_burn")))
                        m_configVerifyAfterBurn = prefs.value(QStringLiteral("verify_after_burn")).toBool(false);
                    const QString mode = prefs.value(QStringLiteral("split_mode")).toString();
                    if (mode == QLatin1String("fill_gaps"))
                        m_splitMode = QStringLiteral("fill-gaps");
                    else if (mode == QLatin1String("sequential"))
                        m_splitMode = QStringLiteral("sequential");
                });
}

void Backend::saveConfig(const QVariantMap &values) {
    m_configSourcePath = values.value(QStringLiteral("source_path"), m_configSourcePath).toString().trimmed();
    m_downloadDest = values.value(QStringLiteral("download_dir"), m_downloadDest).toString().trimmed();
    m_configAcoustIdKey = values.value(QStringLiteral("acoustid_api_key"), m_configAcoustIdKey).toString().trimmed();
    m_downloadFormat = values.value(QStringLiteral("download_format"), m_downloadFormat).toString();
    m_configDownloadQuality = values.value(QStringLiteral("download_quality"), m_configDownloadQuality).toString();
    m_createPlaylistSubfolder = values.value(QStringLiteral("download_playlist_subfolder"), m_createPlaylistSubfolder).toBool();
    m_configSkipExisting = values.value(QStringLiteral("download_skip_existing"), m_configSkipExisting).toBool();
    m_configCookiesBrowser = values.value(QStringLiteral("download_cookies_browser"), m_configCookiesBrowser).toString().trimmed();
    m_configBurnDevice = values.value(QStringLiteral("burn_device"), m_configBurnDevice).toString().trimmed();
    if (m_configBurnDevice.isEmpty())
        m_configBurnDevice = QStringLiteral("/dev/sr0");
    m_configBurnSpeed = qMax(1, values.value(QStringLiteral("burn_speed"), m_configBurnSpeed).toInt());
    m_configBurnEject = values.value(QStringLiteral("burn_eject"), m_configBurnEject).toBool();
    m_configNormalizeAudio = values.value(QStringLiteral("normalize_audio"), m_configNormalizeAudio).toBool();
    m_configCdText = values.value(QStringLiteral("cd_text"), m_configCdText).toBool();
    m_configVerifyAfterBurn = values.value(QStringLiteral("verify_after_burn"), m_configVerifyAfterBurn).toBool();
    const QString splitUi = values.value(QStringLiteral("split_mode"), m_splitMode).toString();
    m_splitMode = (splitUi == QLatin1String("fill-gaps") || splitUi == QLatin1String("fill_gaps"))
                      ? QStringLiteral("fill-gaps")
                      : QStringLiteral("sequential");

    QJsonObject payload;
    payload[QStringLiteral("burn_device")] = m_configBurnDevice;
    payload[QStringLiteral("burn_speed")] = m_configBurnSpeed;
    payload[QStringLiteral("burn_eject")] = m_configBurnEject;
    payload[QStringLiteral("normalize_audio")] = m_configNormalizeAudio;
    payload[QStringLiteral("cd_text")] = m_configCdText;
    payload[QStringLiteral("verify_after_burn")] = m_configVerifyAfterBurn;
    payload[QStringLiteral("split_mode")] =
        (m_splitMode == QLatin1String("fill-gaps")) ? QStringLiteral("fill_gaps") : QStringLiteral("sequential");
    payload[QStringLiteral("source_path")] = m_configSourcePath.isEmpty() ? QJsonValue(QJsonValue::Null) : QJsonValue(m_configSourcePath);
    payload[QStringLiteral("dest_path")] = QJsonValue(QJsonValue::Null);
    payload[QStringLiteral("acoustid_api_key")] = m_configAcoustIdKey.isEmpty() ? QJsonValue(QJsonValue::Null) : QJsonValue(m_configAcoustIdKey);
    payload[QStringLiteral("download_format")] = m_downloadFormat;
    payload[QStringLiteral("download_quality")] = m_configDownloadQuality;
    payload[QStringLiteral("download_dir")] = m_downloadDest.isEmpty() ? QJsonValue(QJsonValue::Null) : QJsonValue(m_downloadDest);
    payload[QStringLiteral("download_skip_existing")] = m_configSkipExisting;
    payload[QStringLiteral("download_playlist_subfolder")] = m_createPlaylistSubfolder;
    payload[QStringLiteral("download_cookies_browser")] = m_configCookiesBrowser.isEmpty() ? QJsonValue(QJsonValue::Null) : QJsonValue(m_configCookiesBrowser);

    m_configFeedback.clear();
    auto *proc = new QProcess(this);
    trackProcess(proc);
    ++m_runningJobs;
    emit stateChanged();

    connect(proc, &QProcess::finished, this, [this, proc](int exitCode, QProcess::ExitStatus status) {
        --m_runningJobs;
        const QByteArray err = proc->readAllStandardError();
        proc->deleteLater();
        if (status != QProcess::NormalExit || exitCode != 0) {
            const QString msg = QString::fromUtf8(err).trimmed();
            m_configFeedback = msg.isEmpty() ? QStringLiteral("Failed to save settings.") : msg;
            m_statusMessage = m_configFeedback;
        } else {
            m_configFeedback = QStringLiteral("Saved");
            m_statusMessage = QStringLiteral("Settings saved to config.toml.");
        }
        emit stateChanged();
    });

    connect(proc, &QProcess::errorOccurred, this, [this, proc](QProcess::ProcessError) {
        if (proc->state() == QProcess::NotRunning && m_runningJobs > 0) {
            --m_runningJobs;
            m_configFeedback = proc->errorString();
            m_statusMessage = m_configFeedback;
            proc->deleteLater();
            emit stateChanged();
        }
    });

    proc->start(m_coreBinary, {QStringLiteral("config-set"), QStringLiteral("--stdin"), QStringLiteral("--json")});
    proc->write(QJsonDocument(payload).toJson(QJsonDocument::Compact));
    proc->closeWriteChannel();
}

void Backend::pickConfigSourceFolder() {
    if (!m_folderPicker)
        return;
    const QString start = m_configSourcePath.isEmpty() ? QDir::homePath() : m_configSourcePath;
    m_folderPicker->pickDirectory(QStringLiteral("Choose Default Collection Folder"), start,
                                  [this](const QString &path, const QString &err) {
                                      if (!err.isEmpty()) {
                                          m_configFeedback = err;
                                          emit stateChanged();
                                          return;
                                      }
                                      if (!path.isEmpty()) {
                                          m_configSourcePath = path;
                                          emit stateChanged();
                                      }
                                  });
}
