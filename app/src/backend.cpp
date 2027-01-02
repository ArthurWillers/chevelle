#include "backend.h"

#include <QCoreApplication>
#include <QDir>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonObject>
#include <QRegularExpression>
#include <QSaveFile>
#include <QStandardPaths>
#include <QVariantMap>
#include <algorithm>
#include <memory>

namespace {

QString stripAnsiCodes(const QString &input) {
    static const QRegularExpression re(QStringLiteral("\\x1b\\[[0-9;?]*[ -/]*[@-~]"));
    QString out = input;
    out.remove(re);
    return out;
}

QString coverSourceLabel(const QString &explicitSource, const QString &url) {
    const QString cleaned = explicitSource.trimmed();
    if (!cleaned.isEmpty())
        return cleaned;
    const QString lower = url.toLower();
    if (lower.contains(QLatin1String("coverartarchive.org/release-group/")))
        return QStringLiteral("Cover Art Archive (release-group)");
    if (lower.contains(QLatin1String("coverartarchive.org/release/")))
        return QStringLiteral("Cover Art Archive (release)");
    if (lower.contains(QLatin1String("mzstatic.com")))
        return QStringLiteral("iTunes");
    if (lower.contains(QLatin1String("dzcdn.net")))
        return QStringLiteral("Deezer");
    return url.isEmpty() ? QString() : QStringLiteral("Official CDN");
}

QString sourceBadgeLabel(const QString &matchedBy) {
    if (matchedBy == QLatin1String("deezer_fallback"))
        return QStringLiteral("Deezer");
    if (matchedBy == QLatin1String("itunes_fallback"))
        return QStringLiteral("iTunes");
    if (matchedBy == QLatin1String("ai_suggestion"))
        return QStringLiteral("AI");
    if (matchedBy == QLatin1String("manual_search") || matchedBy == QLatin1String("manual_edit"))
        return QStringLiteral("Manual");
    if (matchedBy == QLatin1String("recording_mbid") || matchedBy == QLatin1String("acoustid")
        || matchedBy == QLatin1String("title") || matchedBy == QLatin1String("track_number_and_duration"))
        return QStringLiteral("AcoustID");
    return matchedBy.isEmpty() ? QString() : QStringLiteral("Match");
}

QString computePreviewGroupKey(const QJsonObject &after, const QString &mode) {
    if (mode == QLatin1String("artist")) {
        const QString artist = after.value(QStringLiteral("artist")).toString().trimmed();
        return artist.isEmpty() ? QStringLiteral("(unknown artist)") : artist.toLower();
    }
    const QString album = after.value(QStringLiteral("album")).toString().trimmed();
    QString aa = after.value(QStringLiteral("album_artist")).toString().trimmed();
    if (aa.isEmpty())
        aa = after.value(QStringLiteral("artist")).toString().trimmed();
    if (album.isEmpty())
        return QStringLiteral("(unknown album)||");
    return album.toLower() + QStringLiteral("||") + aa.toLower();
}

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

QString cleanFilenameStemToQuery(const QString &fileName) {
    QString stem = QFileInfo(fileName).completeBaseName();
    stem.replace(QLatin1Char('_'), QLatin1Char(' '));
    stem.remove(QRegularExpression(QStringLiteral("^\\d+[\\s._-]+")));
    stem.replace(QStringLiteral(" - "), QStringLiteral(" "));
    stem.remove(QRegularExpression(QStringLiteral("(?i)\\b(official\\s+music\\s+video|official\\s+lyric\\s+video|official\\s+video\\s+clip|official\\s+video|official\\s+audio|music\\s+video|lyric\\s+video|video\\s+clip|official|video|lyrics|remastered|remaster|version|4k|uhd|hd|hq)\\b")));
    stem.remove(QRegularExpression(QStringLiteral("\\b(19|20)\\d{2}\\b")));
    stem = stem.simplified();
    return stem;
}

QString sanitizeBasenameForPreview(const QString &raw, const QString &originalPath) {
    QString name = QFileInfo(raw.trimmed()).fileName();
    if (name.isEmpty())
        return {};
    name.replace(QRegularExpression(QStringLiteral("[/\\\\:*?\"<>|]")), QStringLiteral(" "));
    name.replace(QStringLiteral(".."), QStringLiteral(" "));
    name = name.simplified();
    const QString origExt = QFileInfo(originalPath).suffix().toLower();
    if (!origExt.isEmpty() && !name.contains(QLatin1Char('.')))
        name += QLatin1Char('.') + origExt;
    return name;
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
        if (!proc)
            continue;
        proc->disconnect(this);
        if (proc->state() == QProcess::NotRunning)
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

    auto cb = std::make_shared<std::function<void(const QJsonDocument &, const QString &)>>(std::move(onDone));
    auto doneFlag = std::make_shared<bool>(false);

    connect(proc, &QProcess::finished, this,
            [this, proc, cb, doneFlag](int exitCode, QProcess::ExitStatus status) {
                if (*doneFlag)
                    return;
                *doneFlag = true;
                m_runningJobs = qMax(0, m_runningJobs - 1);
                const QByteArray out = proc->readAllStandardOutput();
                const QByteArray err = proc->readAllStandardError();
                proc->deleteLater();

                if (cb && *cb) {
                    if (status != QProcess::NormalExit || exitCode != 0) {
                        const QString errMsg = QString::fromUtf8(err).trimmed();
                        (*cb)(QJsonDocument(),
                              errMsg.isEmpty() ? QStringLiteral("Core command failed (exit %1)").arg(exitCode) : errMsg);
                    } else {
                        QJsonParseError parseError;
                        const QJsonDocument doc = QJsonDocument::fromJson(out, &parseError);
                        if (parseError.error != QJsonParseError::NoError) {
                            (*cb)(QJsonDocument(), QStringLiteral("Invalid JSON from core: %1").arg(parseError.errorString()));
                        } else {
                            (*cb)(doc, QString());
                        }
                    }
                }
                emit stateChanged();
            });

    connect(proc, &QProcess::errorOccurred, this, [this, proc, cb, doneFlag](QProcess::ProcessError) {
        if (*doneFlag)
            return;
        if (proc->state() == QProcess::NotRunning) {
            *doneFlag = true;
            m_runningJobs = qMax(0, m_runningJobs - 1);
            const QString msg = proc->errorString();
            proc->deleteLater();
            if (cb && *cb)
                (*cb)(QJsonDocument(), msg);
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
    m_groupedTagPreview.clear();
    m_filePlansJson = QJsonArray();
    m_filePlanSelected.clear();
    m_currentPlanMeta = QJsonObject();
    m_focusedPreviewIndex = -1;
    m_unmatchedFiles.clear();
    m_unmatchedFullPaths.clear();
    m_unmatchedTrackRows.clear();
    m_missingTracks.clear();
    m_coverUrl.clear();
    m_coverSource.clear();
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
    if (m_focusedPreviewIndex >= 0 && m_focusedPreviewIndex < m_tagPreview.size()) {
        const QString cov = m_tagPreview[m_focusedPreviewIndex].toMap().value(QStringLiteral("coverUrl")).toString();
        if (!cov.isEmpty())
            return cov;
    }
    if (!m_coverUrl.isEmpty())
        return m_coverUrl;
    if (m_focusedCandidateIndex >= 0 && m_focusedCandidateIndex < m_candidates.size())
        return m_candidates[m_focusedCandidateIndex].toMap().value(QStringLiteral("coverUrl")).toString();
    return {};
}

QString Backend::activeCoverSource() const {
    if (m_focusedPreviewIndex >= 0 && m_focusedPreviewIndex < m_tagPreview.size()) {
        const QVariantMap row = m_tagPreview[m_focusedPreviewIndex].toMap();
        const QString cov = row.value(QStringLiteral("coverUrl")).toString();
        const QString src = row.value(QStringLiteral("coverSource")).toString();
        if (!src.isEmpty() || !cov.isEmpty())
            return coverSourceLabel(src, cov);
    }
    if (!m_coverSource.isEmpty() || !m_coverUrl.isEmpty())
        return coverSourceLabel(m_coverSource, m_coverUrl);
    if (m_focusedCandidateIndex >= 0 && m_focusedCandidateIndex < m_candidates.size()) {
        const QString cov = m_candidates[m_focusedCandidateIndex].toMap().value(QStringLiteral("coverUrl")).toString();
        if (!cov.isEmpty())
            return coverSourceLabel(QString(), cov);
    }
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
    if (m_focusedPreviewIndex >= 0 && m_focusedPreviewIndex < m_tagPreview.size()) {
        const QString al = m_tagPreview[m_focusedPreviewIndex].toMap().value(QStringLiteral("afterAlbum")).toString();
        if (!al.isEmpty())
            return al;
    }
    if (!m_albumTitle.isEmpty())
        return m_albumTitle;
    if (m_focusedCandidateIndex >= 0 && m_focusedCandidateIndex < m_candidates.size())
        return m_candidates[m_focusedCandidateIndex].toMap().value(QStringLiteral("title")).toString();
    return {};
}

QString Backend::activeAlbumArtist() const {
    if (m_focusedPreviewIndex >= 0 && m_focusedPreviewIndex < m_tagPreview.size()) {
        const QString ar = m_tagPreview[m_focusedPreviewIndex].toMap().value(QStringLiteral("afterArtist")).toString();
        if (!ar.isEmpty())
            return ar;
    }
    if (!m_albumArtist.isEmpty())
        return m_albumArtist;
    if (m_focusedCandidateIndex >= 0 && m_focusedCandidateIndex < m_candidates.size())
        return m_candidates[m_focusedCandidateIndex].toMap().value(QStringLiteral("artist")).toString();
    return {};
}

QString Backend::activeAlbumYear() const {
    if (m_focusedPreviewIndex >= 0 && m_focusedPreviewIndex < m_tagPreview.size()) {
        const QString yr = m_tagPreview[m_focusedPreviewIndex].toMap().value(QStringLiteral("afterYear")).toString();
        if (!yr.isEmpty())
            return yr;
    }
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

bool Backend::canUseAiAssist() const {
    if (m_folderPath.isEmpty() || busy())
        return false;
    return !m_unmatchedFiles.isEmpty() || m_identifyDecision == QLatin1String("ambiguous");
}

bool Backend::canVerifyWithAi() const {
    return !m_folderPath.isEmpty() && !busy() && !m_filePlansJson.isEmpty();
}

int Backend::tagPreviewSelectedCount() const {
    int count = 0;
    for (bool sel : m_filePlanSelected) {
        if (sel)
            ++count;
    }
    return count;
}

bool Backend::allTagPreviewSelected() const {
    if (m_filePlanSelected.isEmpty())
        return false;
    for (bool sel : m_filePlanSelected) {
        if (!sel)
            return false;
    }
    return true;
}

void Backend::toggleTagPreviewItem(int index) {
    if (index < 0 || index >= m_filePlanSelected.size())
        return;
    m_filePlanSelected[index] = !m_filePlanSelected[index];
    rebuildTagPreview();
    emit stateChanged();
}

void Backend::toggleTagPreviewGroup(const QString &groupKey) {
    QList<int> indices;
    bool allSelected = true;
    for (int i = 0; i < m_filePlansJson.size(); ++i) {
        const QJsonObject after = m_filePlansJson[i].toObject().value(QStringLiteral("after")).toObject();
        if (computePreviewGroupKey(after, m_previewGroupMode) == groupKey) {
            indices.append(i);
            if (i >= m_filePlanSelected.size() || !m_filePlanSelected[i])
                allSelected = false;
        }
    }
    if (indices.isEmpty())
        return;
    const bool target = !allSelected;
    for (int idx : indices) {
        if (idx < m_filePlanSelected.size())
            m_filePlanSelected[idx] = target;
    }
    rebuildTagPreview();
    emit stateChanged();
}

void Backend::setPreviewGroupMode(const QString &mode) {
    QString normalized = mode.trimmed().toLower();
    if (normalized != QLatin1String("album") && normalized != QLatin1String("artist")
        && normalized != QLatin1String("flat")) {
        return;
    }
    if (m_previewGroupMode == normalized)
        return;
    m_previewGroupMode = normalized;
    rebuildTagPreview();
    emit stateChanged();
}

void Backend::dismissIdentifyWarnings() {
    if (m_identifyWarnings.isEmpty() && m_identifyReason.isEmpty())
        return;
    m_identifyWarnings.clear();
    m_identifyReason.clear();
    emit stateChanged();
}

QVariantMap Backend::focusedPreviewTrack() const {
    if (m_focusedPreviewIndex < 0 || m_focusedPreviewIndex >= m_tagPreview.size())
        return {};
    return m_tagPreview[m_focusedPreviewIndex].toMap();
}

void Backend::selectAllTagPreviewItems(bool selected) {
    for (int i = 0; i < m_filePlanSelected.size(); ++i)
        m_filePlanSelected[i] = selected;
    rebuildTagPreview();
    emit stateChanged();
}

void Backend::focusTagPreviewItem(int index) {
    if (index < 0 || index >= m_tagPreview.size())
        return;
    if (m_focusedPreviewIndex != index) {
        m_focusedPreviewIndex = index;
        emit stateChanged();
    }
}

void Backend::toggleRenameFilesOnApply() {
    m_renameFilesOnApply = !m_renameFilesOnApply;
    emit stateChanged();
}

void Backend::openTrackFix(const QString &path) {
    const QString target = path.trimmed();
    if (target.isEmpty())
        return;

    m_activeFixPath = target;
    m_activeFixFile = QFileInfo(target).fileName();
    m_manualSearchResults.clear();
    m_manualSearchResultsJson = QJsonArray();
    m_manualSearchBusy = false;

    m_activeFixTitle.clear();
    m_activeFixArtist.clear();
    m_activeFixAlbum.clear();
    m_activeFixYear.clear();
    m_activeFixTrackNum.clear();
    m_activeFixFilename.clear();

    for (const QJsonValue &v : m_filePlansJson) {
        const QJsonObject fp = v.toObject();
        if (fp.value(QStringLiteral("path")).toString() == target) {
            const QJsonObject after = fp.value(QStringLiteral("after")).toObject();
            m_activeFixTitle = after.value(QStringLiteral("title")).toString();
            m_activeFixArtist = after.value(QStringLiteral("artist")).toString();
            m_activeFixAlbum = after.value(QStringLiteral("album")).toString();
            const int yr = after.value(QStringLiteral("year")).toInt();
            m_activeFixYear = yr > 0 ? QString::number(yr) : QString();
            const int tn = after.value(QStringLiteral("track_number")).toInt();
            m_activeFixTrackNum = tn > 0 ? QString::number(tn) : QString();
            m_activeFixFilename = fp.value(QStringLiteral("proposed_filename")).toString();
            break;
        }
    }

    if (m_activeFixTitle.isEmpty()) {
        const QString cleaned = cleanFilenameStemToQuery(m_activeFixFile);
        m_activeFixTitle = cleaned;
    }
    if (m_activeFixFilename.isEmpty())
        m_activeFixFilename = m_activeFixFile;

    emit stateChanged();
}

void Backend::searchTrackManual(const QString &query) {
    const QString trimmed = query.trimmed();
    if (trimmed.isEmpty() || m_manualSearchBusy)
        return;

    m_manualSearchBusy = true;
    m_manualSearchResults.clear();
    m_manualSearchResultsJson = QJsonArray();
    m_statusMessage = QStringLiteral("Searching '%1'…").arg(trimmed);
    emit stateChanged();

    runCoreJson({QStringLiteral("search-track"), QStringLiteral("--query"), trimmed,
                 QStringLiteral("--limit"), QStringLiteral("12"), QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    m_manualSearchBusy = false;
                    if (!err.isEmpty()) {
                        m_statusMessage = cleanHumanMessage(err);
                        return;
                    }
                    const QJsonArray arr = doc.object().value(QStringLiteral("results")).toArray();
                    m_manualSearchResultsJson = arr;
                    QVariantList list;
                    for (const QJsonValue &v : arr) {
                        const QJsonObject r = v.toObject();
                        QVariantMap row;
                        row[QStringLiteral("source")] = r.value(QStringLiteral("source")).toString();
                        row[QStringLiteral("title")] = r.value(QStringLiteral("title")).toString();
                        row[QStringLiteral("artist")] = r.value(QStringLiteral("artist")).toString();
                        row[QStringLiteral("album")] = r.value(QStringLiteral("album")).toString();
                        const int yr = r.value(QStringLiteral("year")).toInt();
                        row[QStringLiteral("year")] = yr > 0 ? QString::number(yr) : QString();
                        row[QStringLiteral("coverUrl")] = r.value(QStringLiteral("cover_art_url")).toString();
                        row[QStringLiteral("externalUrl")] = r.value(QStringLiteral("external_url")).toString();
                        list.append(row);
                    }
                    m_manualSearchResults = list;
                    m_statusMessage = QStringLiteral("Found %1 result(s).").arg(list.size());
                });
}

void Backend::applyManualSearchResult(int resultIndex) {
    if (m_activeFixPath.isEmpty() || resultIndex < 0 || resultIndex >= m_manualSearchResultsJson.size())
        return;

    const QJsonObject r = m_manualSearchResultsJson[resultIndex].toObject();
    QJsonObject beforeObj;
    int existingIdx = -1;
    for (int i = 0; i < m_filePlansJson.size(); ++i) {
        const QJsonObject fp = m_filePlansJson[i].toObject();
        if (fp.value(QStringLiteral("path")).toString() == m_activeFixPath) {
            beforeObj = fp.value(QStringLiteral("before")).toObject();
            existingIdx = i;
            break;
        }
    }

    const QString title = r.value(QStringLiteral("title")).toString();
    const QString artist = r.value(QStringLiteral("artist")).toString();
    const QString cover = r.value(QStringLiteral("cover_art_url")).toString();
    if (!beforeObj.contains(QStringLiteral("has_cover")))
        beforeObj[QStringLiteral("has_cover")] = false;

    QJsonObject afterObj;
    afterObj[QStringLiteral("title")] = title;
    afterObj[QStringLiteral("artist")] = artist;
    afterObj[QStringLiteral("album")] = r.value(QStringLiteral("album")).toString();
    afterObj[QStringLiteral("album_artist")] = r.value(QStringLiteral("album_artist")).toString(artist);
    const int yr = r.value(QStringLiteral("year")).toInt();
    afterObj[QStringLiteral("year")] = yr > 0 ? QJsonValue(yr) : QJsonValue(QJsonValue::Null);
    afterObj[QStringLiteral("track_number")] = r.value(QStringLiteral("track_number"));
    afterObj[QStringLiteral("track_total")] = r.value(QStringLiteral("track_total"));
    afterObj[QStringLiteral("disc_number")] = r.value(QStringLiteral("disc_number"));
    afterObj[QStringLiteral("disc_total")] = r.value(QStringLiteral("disc_total"));
    afterObj[QStringLiteral("genre")] = r.value(QStringLiteral("genre"));
    afterObj[QStringLiteral("recording_mbid")] = r.value(QStringLiteral("recording_mbid"));
    afterObj[QStringLiteral("release_mbid")] = r.value(QStringLiteral("release_mbid"));
    afterObj[QStringLiteral("has_cover")] = !cover.isEmpty();

    QString proposed = artist.isEmpty() ? title : (artist + QStringLiteral(" - ") + title);
    proposed = sanitizeBasenameForPreview(proposed, m_activeFixPath);

    QJsonObject fp;
    fp[QStringLiteral("path")] = m_activeFixPath;
    fp[QStringLiteral("before")] = beforeObj;
    fp[QStringLiteral("after")] = afterObj;
    fp[QStringLiteral("matched_by")] = QStringLiteral("manual_search");
    if (!cover.isEmpty()) {
        fp[QStringLiteral("cover_art_url")] = cover;
        fp[QStringLiteral("cover_source")] = coverSourceLabel(QString(), cover);
    }
    if (!r.value(QStringLiteral("release_group_mbid")).toString().isEmpty())
        fp[QStringLiteral("release_group_mbid")] = r.value(QStringLiteral("release_group_mbid")).toString();
    if (!proposed.isEmpty())
        fp[QStringLiteral("proposed_filename")] = proposed;

    if (existingIdx >= 0) {
        m_filePlansJson[existingIdx] = fp;
        m_filePlanSelected[existingIdx] = true;
        m_focusedPreviewIndex = existingIdx;
    } else {
        m_filePlansJson.append(fp);
        m_filePlanSelected.append(true);
        m_focusedPreviewIndex = m_filePlansJson.size() - 1;
    }

    const int uIdx = m_unmatchedFullPaths.indexOf(m_activeFixPath);
    if (uIdx >= 0) {
        m_unmatchedFullPaths.removeAt(uIdx);
        if (uIdx < m_unmatchedFiles.size())
            m_unmatchedFiles.removeAt(uIdx);
    }

    if (m_currentPlanMeta.isEmpty()) {
        m_currentPlanMeta[QStringLiteral("release_mbid")] = QStringLiteral("per-track");
        m_currentPlanMeta[QStringLiteral("release_group_mbid")] = QString();
        m_currentPlanMeta[QStringLiteral("album_title")] = QStringLiteral("Manual / Mixed Tag Plan");
        m_currentPlanMeta[QStringLiteral("album_artist")] = QStringLiteral("Reviewed tracks");
    } else if (m_currentPlanMeta.value(QStringLiteral("release_mbid")).toString() != QLatin1String("per-track")) {
        m_currentPlanMeta[QStringLiteral("release_mbid")] = QStringLiteral("per-track");
    }

    rebuildTagPreview();
    writeFilteredPlanJson();
    m_statusMessage = QStringLiteral("Updated '%1' -> %2 — %3").arg(m_activeFixFile, artist, title);
    emit stateChanged();
}

void Backend::saveManualTrackEdit(const QString &title, const QString &artist, const QString &album,
                                  const QString &year, const QString &trackNum,
                                  const QString &proposedFilename) {
    if (m_activeFixPath.isEmpty())
        return;

    QJsonObject fp;
    QJsonObject beforeObj;
    QJsonObject afterObj;
    int existingIdx = -1;
    for (int i = 0; i < m_filePlansJson.size(); ++i) {
        const QJsonObject cur = m_filePlansJson[i].toObject();
        if (cur.value(QStringLiteral("path")).toString() == m_activeFixPath) {
            fp = cur;
            beforeObj = cur.value(QStringLiteral("before")).toObject();
            afterObj = cur.value(QStringLiteral("after")).toObject();
            existingIdx = i;
            break;
        }
    }

    const QString t = title.trimmed();
    const QString a = artist.trimmed();
    const QString al = album.trimmed();
    if (!t.isEmpty())
        afterObj[QStringLiteral("title")] = t;
    if (!a.isEmpty()) {
        afterObj[QStringLiteral("artist")] = a;
        if (afterObj.value(QStringLiteral("album_artist")).toString().isEmpty())
            afterObj[QStringLiteral("album_artist")] = a;
    }
    if (!al.isEmpty())
        afterObj[QStringLiteral("album")] = al;

    bool yrOk = false;
    const int yrVal = year.trimmed().toInt(&yrOk);
    if (yrOk && yrVal > 0)
        afterObj[QStringLiteral("year")] = yrVal;
    bool tnOk = false;
    const int tnVal = trackNum.trimmed().toInt(&tnOk);
    if (tnOk && tnVal > 0)
        afterObj[QStringLiteral("track_number")] = tnVal;

    const QString cleanName = sanitizeBasenameForPreview(proposedFilename, m_activeFixPath);
    if (!cleanName.isEmpty())
        fp[QStringLiteral("proposed_filename")] = cleanName;
    if (!beforeObj.contains(QStringLiteral("has_cover")))
        beforeObj[QStringLiteral("has_cover")] = false;
    if (!afterObj.contains(QStringLiteral("has_cover")))
        afterObj[QStringLiteral("has_cover")] = false;

    fp[QStringLiteral("path")] = m_activeFixPath;
    fp[QStringLiteral("before")] = beforeObj;
    fp[QStringLiteral("after")] = afterObj;
    fp[QStringLiteral("matched_by")] = QStringLiteral("manual_edit");

    if (existingIdx >= 0) {
        m_filePlansJson[existingIdx] = fp;
        m_filePlanSelected[existingIdx] = true;
        m_focusedPreviewIndex = existingIdx;
    } else {
        m_filePlansJson.append(fp);
        m_filePlanSelected.append(true);
        m_focusedPreviewIndex = m_filePlansJson.size() - 1;
    }

    const int uIdx = m_unmatchedFullPaths.indexOf(m_activeFixPath);
    if (uIdx >= 0) {
        m_unmatchedFullPaths.removeAt(uIdx);
        if (uIdx < m_unmatchedFiles.size())
            m_unmatchedFiles.removeAt(uIdx);
    }

    if (m_currentPlanMeta.isEmpty()) {
        m_currentPlanMeta[QStringLiteral("release_mbid")] = QStringLiteral("per-track");
        m_currentPlanMeta[QStringLiteral("release_group_mbid")] = QString();
        m_currentPlanMeta[QStringLiteral("album_title")] = QStringLiteral("Manual / Mixed Tag Plan");
        m_currentPlanMeta[QStringLiteral("album_artist")] = QStringLiteral("Reviewed tracks");
    }

    rebuildTagPreview();
    writeFilteredPlanJson();
    m_statusMessage = QStringLiteral("Saved manual edit for '%1'.").arg(m_activeFixFile);
    emit stateChanged();
}

void Backend::startAiAssistProcess(const QStringList &args, int totalItems, const QString &initialStage) {
    if (m_folderPath.isEmpty() || busy())
        return;

    if (!m_configAiEnabled || m_configAiProvider == QLatin1String("none")) {
        m_statusMessage = QStringLiteral("Enable AI Assist and choose a provider in Settings (5).");
        if (!m_identifyWarnings.contains(m_statusMessage))
            m_identifyWarnings.append(m_statusMessage);
        emit stateChanged();
        return;
    }

    const QString bin = m_coreBinary.isEmpty() ? resolveCoreBinary() : m_coreBinary;
    if (bin.isEmpty()) {
        m_statusMessage = QStringLiteral("Could not find 'chevelle' CLI binary in PATH.");
        emit stateChanged();
        return;
    }

    auto *proc = new QProcess(this);
    trackProcess(proc);
    m_runningJobs++;
    m_identifyActive = true;
    m_identifyCurrent = 0;
    m_identifyTotal = totalItems;
    m_identifyStderrBuf.clear();
    m_identifyStderrNonJson.clear();
    m_taggingStage = initialStage;
    m_statusMessage = m_taggingStage;
    emit stateChanged();

    auto parseStderrLine = [this](const QByteArray &rawLine) {
        const QByteArray line = rawLine.trimmed();
        if (line.isEmpty())
            return;
        QJsonParseError pe;
        const QJsonDocument d = QJsonDocument::fromJson(line, &pe);
        if (pe.error == QJsonParseError::NoError && d.isObject()) {
            const QJsonObject o = d.object();
            if (o.value(QStringLiteral("event")).toString() == QLatin1String("progress")) {
                m_identifyCurrent = o.value(QStringLiteral("current")).toInt();
                m_identifyTotal = o.value(QStringLiteral("total")).toInt();
                const QString stage = o.value(QStringLiteral("stage")).toString();
                const QString fn = o.value(QStringLiteral("filename")).toString();
                m_taggingStage = QStringLiteral("%1 (%2/%3) · %4")
                                     .arg(stage)
                                     .arg(m_identifyCurrent)
                                     .arg(m_identifyTotal)
                                     .arg(fn);
                m_statusMessage = m_taggingStage;
                emit stateChanged();
                return;
            }
        }
        const QString clean = stripAnsiCodes(QString::fromUtf8(line)).trimmed();
        if (!clean.isEmpty()) {
            m_identifyStderrNonJson.append(clean);
            if (m_identifyStderrNonJson.size() > 12)
                m_identifyStderrNonJson.removeFirst();
        }
    };

    connect(proc, &QProcess::readyReadStandardError, this, [this, proc, parseStderrLine]() {
        m_identifyStderrBuf.append(proc->readAllStandardError());
        int nl = m_identifyStderrBuf.indexOf('\n');
        while (nl >= 0) {
            parseStderrLine(m_identifyStderrBuf.left(nl));
            m_identifyStderrBuf.remove(0, nl + 1);
            nl = m_identifyStderrBuf.indexOf('\n');
        }
    });

    connect(proc, &QProcess::finished, this, [this, proc, parseStderrLine](int exitCode, QProcess::ExitStatus exitStatus) {
        const QByteArray out = proc->readAllStandardOutput();
        m_identifyStderrBuf.append(proc->readAllStandardError());
        int nl = m_identifyStderrBuf.indexOf('\n');
        while (nl >= 0) {
            parseStderrLine(m_identifyStderrBuf.left(nl));
            m_identifyStderrBuf.remove(0, nl + 1);
            nl = m_identifyStderrBuf.indexOf('\n');
        }
        if (!m_identifyStderrBuf.trimmed().isEmpty()) {
            parseStderrLine(m_identifyStderrBuf);
            m_identifyStderrBuf.clear();
        }
        m_runningJobs = qMax(0, m_runningJobs - 1);
        proc->deleteLater();

        if (exitStatus != QProcess::NormalExit || exitCode != 0) {
            QString detail = m_identifyStderrNonJson.mid(qMax(0, m_identifyStderrNonJson.size() - 6)).join(QStringLiteral(" "));
            if (detail.size() > 400)
                detail = detail.left(400) + QStringLiteral("…");
            const QString msg = detail.isEmpty()
                                    ? QStringLiteral("AI Assist failed (exit %1).").arg(exitCode)
                                    : cleanHumanMessage(detail);
            handleIdentifyResult({}, msg, true);
            emit stateChanged();
            return;
        }

        QJsonParseError parseErr;
        const QJsonDocument doc = QJsonDocument::fromJson(out, &parseErr);
        if (parseErr.error != QJsonParseError::NoError) {
            handleIdentifyResult({}, QStringLiteral("Invalid JSON from chevelle: %1").arg(parseErr.errorString()), true);
        } else {
            // Merge verified AI suggestions into the existing preview instead of wiping matched tracks!
            handleIdentifyResult(doc, {}, !m_filePlansJson.isEmpty());
        }
        emit stateChanged();
    });

    connect(proc, &QProcess::errorOccurred, this, [this, proc](QProcess::ProcessError) {
        m_runningJobs = qMax(0, m_runningJobs - 1);
        handleIdentifyResult({}, QStringLiteral("Failed to run chevelle: %1").arg(proc->errorString()), true);
        proc->deleteLater();
        emit stateChanged();
    });

    proc->start(bin, args);
}

void Backend::runAiAssist() {
    if (m_folderPath.isEmpty() || busy())
        return;

    QStringList args = {QStringLiteral("ai-assist"), m_folderPath};
    for (const QString &p : m_unmatchedFullPaths) {
        if (!p.isEmpty())
            args << QStringLiteral("--file") << p;
    }
    args << QStringLiteral("--json");
    const int totalItems = m_unmatchedFullPaths.isEmpty() ? m_tracks.size() : m_unmatchedFullPaths.size();
    startAiAssistProcess(args, totalItems, QStringLiteral("Asking optional AI assistant & verifying matches…"));
}

void Backend::verifyMatchesWithAi() {
    if (!canVerifyWithAi())
        return;

    if (!m_tempDir.isValid()) {
        m_statusMessage = QStringLiteral("Failed to create temporary verification plan.");
        emit stateChanged();
        return;
    }

    QJsonObject plan = m_currentPlanMeta;
    if (plan.value(QStringLiteral("release_mbid")).toString().isEmpty())
        plan[QStringLiteral("release_mbid")] = QStringLiteral("per-track");
    if (!plan.contains(QStringLiteral("release_group_mbid")))
        plan[QStringLiteral("release_group_mbid")] = QString();
    if (!plan.contains(QStringLiteral("album_title")))
        plan[QStringLiteral("album_title")] = QStringLiteral("Reviewed Tag Plan");
    if (!plan.contains(QStringLiteral("album_artist")))
        plan[QStringLiteral("album_artist")] = QStringLiteral("Chevelle");
    plan[QStringLiteral("file_plans")] = m_filePlansJson;
    if (!plan.contains(QStringLiteral("unmatched_files")))
        plan[QStringLiteral("unmatched_files")] = QJsonArray();
    if (!plan.contains(QStringLiteral("missing_tracks")))
        plan[QStringLiteral("missing_tracks")] = QJsonArray();

    const QString verifyPlanPath = m_tempDir.filePath(QStringLiteral("verify_plan.json"));
    QSaveFile file(verifyPlanPath);
    file.setDirectWriteFallback(false);
    if (!file.open(QIODevice::WriteOnly)) {
        m_statusMessage = QStringLiteral("Failed to write temporary verification plan.");
        emit stateChanged();
        return;
    }
    file.write(QJsonDocument(plan).toJson(QJsonDocument::Indented));
    if (!file.commit()) {
        m_statusMessage = QStringLiteral("Failed to save temporary verification plan.");
        emit stateChanged();
        return;
    }

    const QStringList args = {
        QStringLiteral("ai-assist"),
        m_folderPath,
        QStringLiteral("--verify"),
        QStringLiteral("--plan"),
        verifyPlanPath,
        QStringLiteral("--json"),
    };
    startAiAssistProcess(args, m_filePlansJson.size(), QStringLiteral("Auditing matched tracks with AI…"));
}

bool Backend::isMixedPlaylistHint() const {
    if (m_identifyPerTrackMode || m_identifyActive)
        return false;
    return m_unmatchedFiles.size() >= 3 && m_unmatchedFiles.size() > m_tagPreview.size();
}

void Backend::identifyCollection() {
    if (m_folderPath.isEmpty())
        return;

    m_identifyActive = true;
    m_identifyCurrent = 0;
    m_identifyTotal = 0;
    m_identifyPerTrackMode = false;
    m_taggingStage = (m_hasFpcalc && hasAcoustIdKey())
                         ? QStringLiteral("Generating fingerprint & querying AcoustID…")
                         : QStringLiteral("Searching MusicBrainz by text…");
    m_statusMessage = m_taggingStage;
    emit stateChanged();

    runCoreJson({QStringLiteral("identify"), m_folderPath, QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) { handleIdentifyResult(doc, err); });
}

void Backend::identifyPerTrack() {
    if (m_folderPath.isEmpty() || busy())
        return;

    const QString bin = m_coreBinary.isEmpty() ? resolveCoreBinary() : m_coreBinary;
    if (bin.isEmpty()) {
        m_statusMessage = QStringLiteral("Could not find 'chevelle' CLI binary in PATH.");
        emit stateChanged();
        return;
    }

    auto *proc = new QProcess(this);
    trackProcess(proc);
    m_runningJobs++;
    m_identifyActive = true;
    m_identifyCurrent = 0;
    m_identifyTotal = m_tracks.size();
    m_identifyPerTrackMode = true;
    m_identifyStderrBuf.clear();
    m_identifyStderrNonJson.clear();
    m_taggingStage = QStringLiteral("Identifying each track (mixed playlist)…");
    m_statusMessage = m_taggingStage;
    emit stateChanged();

    auto parseStderrLine = [this](const QByteArray &rawLine) {
        const QByteArray line = rawLine.trimmed();
        if (line.isEmpty())
            return;
        QJsonParseError pe;
        const QJsonDocument d = QJsonDocument::fromJson(line, &pe);
        if (pe.error == QJsonParseError::NoError && d.isObject()) {
            const QJsonObject o = d.object();
            if (o.value(QStringLiteral("event")).toString() == QLatin1String("progress")) {
                m_identifyCurrent = o.value(QStringLiteral("current")).toInt();
                m_identifyTotal = o.value(QStringLiteral("total")).toInt();
                const QString fn = o.value(QStringLiteral("filename")).toString();
                const int matched = o.value(QStringLiteral("matched")).toInt();
                m_taggingStage = QStringLiteral("Track %1/%2 (%3 matched) · %4")
                                     .arg(m_identifyCurrent)
                                     .arg(m_identifyTotal)
                                     .arg(matched)
                                     .arg(fn);
                m_statusMessage = m_taggingStage;
                emit stateChanged();
                return;
            }
        }
        const QString clean = stripAnsiCodes(QString::fromUtf8(line)).trimmed();
        if (!clean.isEmpty()) {
            m_identifyStderrNonJson.append(clean);
            if (m_identifyStderrNonJson.size() > 12)
                m_identifyStderrNonJson.removeFirst();
        }
    };

    connect(proc, &QProcess::readyReadStandardError, this, [this, proc, parseStderrLine]() {
        m_identifyStderrBuf.append(proc->readAllStandardError());
        int nl = m_identifyStderrBuf.indexOf('\n');
        while (nl >= 0) {
            parseStderrLine(m_identifyStderrBuf.left(nl));
            m_identifyStderrBuf.remove(0, nl + 1);
            nl = m_identifyStderrBuf.indexOf('\n');
        }
    });

    connect(proc, &QProcess::finished, this, [this, proc, parseStderrLine](int exitCode, QProcess::ExitStatus exitStatus) {
        const QByteArray out = proc->readAllStandardOutput();
        m_identifyStderrBuf.append(proc->readAllStandardError());
        int nl = m_identifyStderrBuf.indexOf('\n');
        while (nl >= 0) {
            parseStderrLine(m_identifyStderrBuf.left(nl));
            m_identifyStderrBuf.remove(0, nl + 1);
            nl = m_identifyStderrBuf.indexOf('\n');
        }
        if (!m_identifyStderrBuf.trimmed().isEmpty()) {
            parseStderrLine(m_identifyStderrBuf);
            m_identifyStderrBuf.clear();
        }
        m_runningJobs = qMax(0, m_runningJobs - 1);
        proc->deleteLater();

        if (exitStatus != QProcess::NormalExit || exitCode != 0) {
            QString detail = m_identifyStderrNonJson.mid(qMax(0, m_identifyStderrNonJson.size() - 6)).join(QStringLiteral(" "));
            if (detail.size() > 400)
                detail = detail.left(400) + QStringLiteral("…");
            const QString msg = detail.isEmpty()
                                    ? QStringLiteral("Per-track identification failed (exit %1).").arg(exitCode)
                                    : cleanHumanMessage(detail);
            handleIdentifyResult({}, msg);
            emit stateChanged();
            return;
        }

        QJsonParseError parseErr;
        const QJsonDocument doc = QJsonDocument::fromJson(out, &parseErr);
        if (parseErr.error != QJsonParseError::NoError) {
            handleIdentifyResult({}, QStringLiteral("Invalid JSON from chevelle: %1").arg(parseErr.errorString()));
        } else {
            handleIdentifyResult(doc, {});
        }
        emit stateChanged();
    });

    connect(proc, &QProcess::errorOccurred, this, [this, proc](QProcess::ProcessError) {
        m_runningJobs = qMax(0, m_runningJobs - 1);
        handleIdentifyResult({}, QStringLiteral("Failed to run chevelle: %1").arg(proc->errorString()));
        proc->deleteLater();
        emit stateChanged();
    });

    proc->start(bin, {QStringLiteral("identify"), m_folderPath, QStringLiteral("--per-track"), QStringLiteral("--json")});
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

void Backend::handleIdentifyResult(const QJsonDocument &doc, const QString &err, bool merge) {
    m_identifyActive = false;
    m_identifyCurrent = 0;
    m_identifyTotal = 0;
    m_taggingStage.clear();

    if (!err.isEmpty()) {
        const QString cleaned = cleanHumanMessage(err);
        m_statusMessage = cleaned;
        if (!cleaned.isEmpty() && !m_identifyWarnings.contains(cleaned))
            m_identifyWarnings.append(cleaned);
        return;
    }

    const QJsonObject root = doc.object();
    m_identifyPerTrackMode = root.value(QStringLiteral("per_track")).toBool(false);
    const QJsonObject decision = root.value(QStringLiteral("decision")).toObject();
    if (!merge) {
        m_identifyDecision = decision.value(QStringLiteral("decision")).toString();
        m_identifyReason = cleanHumanMessage(decision.value(QStringLiteral("reason")).toString());
    } else {
        m_identifyReason = cleanHumanMessage(decision.value(QStringLiteral("reason")).toString());
    }

    if (!merge) {
        m_candidates.clear();
        m_focusedCandidateIndex = -1;
    }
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

    if (!merge) {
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
        m_groupedTagPreview.clear();
        m_filePlansJson = QJsonArray();
        m_filePlanSelected.clear();
        m_currentPlanMeta = QJsonObject();
        m_focusedPreviewIndex = -1;
        m_unmatchedFiles.clear();
        m_unmatchedFullPaths.clear();
        m_unmatchedTrackRows.clear();
        m_missingTracks.clear();
        m_coverUrl.clear();
        m_coverSource.clear();
        m_musicBrainzUrl.clear();
        m_albumTitle.clear();
        m_albumArtist.clear();
        m_albumYear.clear();
        m_albumMeta.clear();
        m_planJsonPath.clear();
    }

    const QJsonValue planVal = root.value(QStringLiteral("plan"));
    if (planVal.isObject()) {
        const QJsonObject plan = planVal.toObject();
        if (!merge) {
            m_currentPlanMeta = plan;
            m_currentPlanMeta.remove(QStringLiteral("file_plans"));
            m_albumTitle = plan.value(QStringLiteral("album_title")).toString();
            m_albumArtist = plan.value(QStringLiteral("album_artist")).toString();
            const int yr = plan.value(QStringLiteral("year")).toInt();
            m_albumYear = yr > 0 ? QString::number(yr) : QString();
            m_coverUrl = plan.value(QStringLiteral("cover_art_url")).toString();
            m_coverSource = coverSourceLabel(plan.value(QStringLiteral("cover_source")).toString(), m_coverUrl);
            m_musicBrainzUrl = plan.value(QStringLiteral("musicbrainz_url")).toString();
            if (m_musicBrainzUrl.isEmpty()) {
                const QString rmbid = plan.value(QStringLiteral("release_mbid")).toString();
                if (!rmbid.isEmpty() && rmbid != QLatin1String("per-track"))
                    m_musicBrainzUrl = QStringLiteral("https://musicbrainz.org/release/%1").arg(rmbid);
            }
            if (!m_candidates.isEmpty())
                m_albumMeta = m_candidates.first().toMap().value(QStringLiteral("metaSummary")).toString();

            for (const QJsonValue &v : plan.value(QStringLiteral("file_plans")).toArray()) {
                m_filePlansJson.append(v.toObject());
                m_filePlanSelected.append(true);
            }
            for (const QJsonValue &v : plan.value(QStringLiteral("unmatched_files")).toArray()) {
                const QString fullPath = v.toString();
                m_unmatchedFullPaths.append(fullPath);
                m_unmatchedFiles.append(QFileInfo(fullPath).fileName());
            }
            for (const QJsonValue &v : plan.value(QStringLiteral("missing_tracks")).toArray()) {
                const QJsonObject mt = v.toObject();
                m_missingTracks.append(QStringLiteral("%1. %2")
                                           .arg(mt.value(QStringLiteral("track_number")).toInt())
                                           .arg(mt.value(QStringLiteral("title")).toString()));
            }
        } else {
            // Merge new verified AI plans into existing plan without wiping previously matched tracks
            m_currentPlanMeta[QStringLiteral("release_mbid")] = QStringLiteral("per-track");
            for (const QJsonValue &v : plan.value(QStringLiteral("file_plans")).toArray()) {
                const QJsonObject fp = v.toObject();
                const QString p = fp.value(QStringLiteral("path")).toString();
                int existingIdx = -1;
                for (int i = 0; i < m_filePlansJson.size(); ++i) {
                    if (m_filePlansJson[i].toObject().value(QStringLiteral("path")).toString() == p) {
                        existingIdx = i;
                        break;
                    }
                }
                if (existingIdx >= 0) {
                    m_filePlansJson[existingIdx] = fp;
                    m_filePlanSelected[existingIdx] = true;
                } else {
                    m_filePlansJson.append(fp);
                    m_filePlanSelected.append(true);
                }
                const int uIdx = m_unmatchedFullPaths.indexOf(p);
                if (uIdx >= 0) {
                    m_unmatchedFullPaths.removeAt(uIdx);
                    if (uIdx < m_unmatchedFiles.size())
                        m_unmatchedFiles.removeAt(uIdx);
                }
            }
            if (m_coverUrl.isEmpty()) {
                m_coverUrl = plan.value(QStringLiteral("cover_art_url")).toString();
                m_coverSource = coverSourceLabel(plan.value(QStringLiteral("cover_source")).toString(), m_coverUrl);
            }
            m_albumTitle = QStringLiteral("Mixed Playlist (%1 tracks matched)").arg(m_filePlansJson.size());
        }

        if (m_focusedPreviewIndex < 0 && !m_filePlansJson.isEmpty())
            m_focusedPreviewIndex = 0;
        rebuildTagPreview();
        writeFilteredPlanJson();
    }

    const QJsonArray warnings = root.value(QStringLiteral("warnings")).toArray();
    if (!merge)
        m_identifyWarnings.clear();
    for (const QJsonValue &w : warnings) {
        const QString s = cleanHumanMessage(w.toString());
        if (!s.isEmpty() && !m_identifyWarnings.contains(s))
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

void Backend::rebuildTagPreview() {
    QVariantList preview;
    for (int i = 0; i < m_filePlansJson.size(); ++i) {
        const QJsonObject fp = m_filePlansJson[i].toObject();
        const QJsonObject before = fp.value(QStringLiteral("before")).toObject();
        const QJsonObject after = fp.value(QStringLiteral("after")).toObject();
        const QString path = fp.value(QStringLiteral("path")).toString();
        const int yr = after.value(QStringLiteral("year")).toInt();
        const int trackNumInt = after.value(QStringLiteral("track_number")).toInt();
        const int discNumInt = qMax(1, after.value(QStringLiteral("disc_number")).toInt(1));
        const QString matchedBy = fp.value(QStringLiteral("matched_by")).toString();
        const QString afterAlbum = after.value(QStringLiteral("album")).toString();
        const QString afterArtist = after.value(QStringLiteral("artist")).toString();
        QString albumArtist = after.value(QStringLiteral("album_artist")).toString();
        if (albumArtist.isEmpty())
            albumArtist = afterArtist;

        QVariantMap row;
        row[QStringLiteral("isGroupHeader")] = false;
        row[QStringLiteral("indented")] = false;
        row[QStringLiteral("index")] = i;
        row[QStringLiteral("selected")] = (i < m_filePlanSelected.size()) ? m_filePlanSelected[i] : true;
        row[QStringLiteral("path")] = path;
        row[QStringLiteral("file")] = QFileInfo(path).fileName();
        row[QStringLiteral("beforeTitle")] = before.value(QStringLiteral("title")).toString();
        row[QStringLiteral("afterTitle")] = after.value(QStringLiteral("title")).toString();
        row[QStringLiteral("afterArtist")] = afterArtist;
        row[QStringLiteral("afterAlbumArtist")] = albumArtist;
        row[QStringLiteral("beforeAlbum")] = before.value(QStringLiteral("album")).toString();
        row[QStringLiteral("afterAlbum")] = afterAlbum;
        row[QStringLiteral("afterYear")] = yr > 0 ? QString::number(yr) : QString();
        row[QStringLiteral("trackNumberInt")] = trackNumInt;
        row[QStringLiteral("discNumberInt")] = discNumInt;
        row[QStringLiteral("trackNum")] = QStringLiteral("%1/%2")
                                              .arg(trackNumInt)
                                              .arg(after.value(QStringLiteral("track_total")).toInt());
        row[QStringLiteral("matchedBy")] = matchedBy;
        row[QStringLiteral("sourceBadge")] = sourceBadgeLabel(matchedBy);
        const QString covUrl = fp.value(QStringLiteral("cover_art_url")).toString();
        row[QStringLiteral("coverUrl")] = covUrl;
        row[QStringLiteral("coverSource")] = coverSourceLabel(fp.value(QStringLiteral("cover_source")).toString(), covUrl);
        row[QStringLiteral("proposedFilename")] = fp.value(QStringLiteral("proposed_filename")).toString();
        row[QStringLiteral("groupKey")] = computePreviewGroupKey(after, m_previewGroupMode);
        preview.append(row);
    }
    m_tagPreview = preview;

    QVariantList grouped;
    if (m_previewGroupMode == QLatin1String("flat")) {
        grouped = preview;
    } else {
        struct GroupBucket {
            QString key;
            QString title;
            QString subtitle;
            QString coverUrl;
            QString year;
            QList<QVariantMap> tracks;
            QStringList distinctAlbums;
        };
        QList<GroupBucket> buckets;
        QHash<QString, int> bucketIdx;

        for (const QVariant &v : preview) {
            const QVariantMap row = v.toMap();
            const QString key = row.value(QStringLiteral("groupKey")).toString();
            int bi = bucketIdx.value(key, -1);
            if (bi < 0) {
                GroupBucket b;
                b.key = key;
                if (m_previewGroupMode == QLatin1String("artist")) {
                    const QString artist = row.value(QStringLiteral("afterArtist")).toString().trimmed();
                    b.title = artist.isEmpty() ? QStringLiteral("Unknown Artist") : artist;
                } else {
                    const QString album = row.value(QStringLiteral("afterAlbum")).toString().trimmed();
                    b.title = album.isEmpty() ? QStringLiteral("Unknown Album") : album;
                    b.subtitle = row.value(QStringLiteral("afterAlbumArtist")).toString().trimmed();
                    b.year = row.value(QStringLiteral("afterYear")).toString().trimmed();
                }
                bi = buckets.size();
                buckets.append(b);
                bucketIdx.insert(key, bi);
            }
            GroupBucket &bucket = buckets[bi];
            if (bucket.coverUrl.isEmpty())
                bucket.coverUrl = row.value(QStringLiteral("coverUrl")).toString();
            if (bucket.year.isEmpty())
                bucket.year = row.value(QStringLiteral("afterYear")).toString().trimmed();
            const QString al = row.value(QStringLiteral("afterAlbum")).toString().trimmed();
            if (!al.isEmpty() && !bucket.distinctAlbums.contains(al))
                bucket.distinctAlbums.append(al);
            bucket.tracks.append(row);
        }

        std::sort(buckets.begin(), buckets.end(), [](const GroupBucket &a, const GroupBucket &b) {
            const bool aUnk = a.key.startsWith(QLatin1String("(unknown"));
            const bool bUnk = b.key.startsWith(QLatin1String("(unknown"));
            if (aUnk != bUnk)
                return !aUnk;
            return QString::compare(a.title, b.title, Qt::CaseInsensitive) < 0;
        });

        for (GroupBucket &bucket : buckets) {
            if (m_previewGroupMode == QLatin1String("album")) {
                std::sort(bucket.tracks.begin(), bucket.tracks.end(), [](const QVariantMap &a, const QVariantMap &b) {
                    const int da = a.value(QStringLiteral("discNumberInt")).toInt();
                    const int db = b.value(QStringLiteral("discNumberInt")).toInt();
                    if (da != db)
                        return da < db;
                    const int ta = a.value(QStringLiteral("trackNumberInt")).toInt();
                    const int tb = b.value(QStringLiteral("trackNumberInt")).toInt();
                    if (ta != tb)
                        return ta < tb;
                    return QString::compare(a.value(QStringLiteral("file")).toString(),
                                            b.value(QStringLiteral("file")).toString(),
                                            Qt::CaseInsensitive) < 0;
                });
            } else {
                std::sort(bucket.tracks.begin(), bucket.tracks.end(), [](const QVariantMap &a, const QVariantMap &b) {
                    const int alCmp = QString::compare(a.value(QStringLiteral("afterAlbum")).toString(),
                                                       b.value(QStringLiteral("afterAlbum")).toString(),
                                                       Qt::CaseInsensitive);
                    if (alCmp != 0)
                        return alCmp < 0;
                    const int ta = a.value(QStringLiteral("trackNumberInt")).toInt();
                    const int tb = b.value(QStringLiteral("trackNumberInt")).toInt();
                    if (ta != tb)
                        return ta < tb;
                    return QString::compare(a.value(QStringLiteral("file")).toString(),
                                            b.value(QStringLiteral("file")).toString(),
                                            Qt::CaseInsensitive) < 0;
                });
            }

            int selCount = 0;
            for (const QVariantMap &tr : bucket.tracks) {
                if (tr.value(QStringLiteral("selected")).toBool())
                    ++selCount;
            }

            QString subtitle;
            if (m_previewGroupMode == QLatin1String("artist")) {
                subtitle = QStringLiteral("%1 album(s)").arg(qMax(1, bucket.distinctAlbums.size()));
            } else {
                subtitle = bucket.subtitle;
                if (!bucket.year.isEmpty())
                    subtitle = subtitle.isEmpty() ? bucket.year : (subtitle + QStringLiteral(" · ") + bucket.year);
            }

            QVariantMap header;
            header[QStringLiteral("isGroupHeader")] = true;
            header[QStringLiteral("groupKey")] = bucket.key;
            header[QStringLiteral("groupTitle")] = bucket.title;
            header[QStringLiteral("groupSubtitle")] = subtitle;
            header[QStringLiteral("groupCount")] = bucket.tracks.size();
            header[QStringLiteral("groupSelectedCount")] = selCount;
            header[QStringLiteral("groupAllSelected")] = (!bucket.tracks.isEmpty() && selCount == bucket.tracks.size());
            header[QStringLiteral("groupCoverUrl")] = bucket.coverUrl;
            grouped.append(header);

            for (QVariantMap tr : bucket.tracks) {
                tr[QStringLiteral("isGroupHeader")] = false;
                tr[QStringLiteral("indented")] = true;
                grouped.append(tr);
            }
        }
    }
    m_groupedTagPreview = grouped;

    QVariantList unmatchedRows;
    for (int i = 0; i < m_unmatchedFullPaths.size(); ++i) {
        const QString fullPath = m_unmatchedFullPaths[i];
        const QString fn = QFileInfo(fullPath).fileName();
        QVariantMap row;
        row[QStringLiteral("path")] = fullPath;
        row[QStringLiteral("file")] = fn;
        row[QStringLiteral("defaultQuery")] = cleanFilenameStemToQuery(fn);
        unmatchedRows.append(row);
    }
    m_unmatchedTrackRows = unmatchedRows;
}

bool Backend::writeFilteredPlanJson() {
    if (!m_tempDir.isValid())
        return false;

    QJsonArray selectedPlans;
    for (int i = 0; i < m_filePlansJson.size(); ++i) {
        if (i < m_filePlanSelected.size() && m_filePlanSelected[i])
            selectedPlans.append(m_filePlansJson[i]);
    }

    QJsonObject plan = m_currentPlanMeta;
    if (plan.value(QStringLiteral("release_mbid")).toString().isEmpty())
        plan[QStringLiteral("release_mbid")] = QStringLiteral("per-track");
    if (!plan.contains(QStringLiteral("release_group_mbid")))
        plan[QStringLiteral("release_group_mbid")] = QString();
    if (!plan.contains(QStringLiteral("album_title")))
        plan[QStringLiteral("album_title")] = QStringLiteral("Reviewed Tag Plan");
    if (!plan.contains(QStringLiteral("album_artist")))
        plan[QStringLiteral("album_artist")] = QStringLiteral("Chevelle");
    plan[QStringLiteral("file_plans")] = selectedPlans;
    if (!plan.contains(QStringLiteral("unmatched_files")))
        plan[QStringLiteral("unmatched_files")] = QJsonArray();
    if (!plan.contains(QStringLiteral("missing_tracks")))
        plan[QStringLiteral("missing_tracks")] = QJsonArray();

    const QString planPath = m_tempDir.filePath(QStringLiteral("album_plan.json"));
    QSaveFile file(planPath);
    file.setDirectWriteFallback(false);
    if (!file.open(QIODevice::WriteOnly))
        return false;
    file.write(QJsonDocument(plan).toJson(QJsonDocument::Indented));
    if (!file.commit())
        return false;
    m_planJsonPath = planPath;
    return true;
}

void Backend::applyTags() {
    if (!canApplyTags())
        return;
    if (!writeFilteredPlanJson()) {
        m_statusMessage = QStringLiteral("Failed to write temporary tag plan.");
        emit stateChanged();
        return;
    }

    m_applyTagsActive = true;
    m_taggingStage = m_renameFilesOnApply
                         ? QStringLiteral("Writing tags, cover art & renaming files…")
                         : QStringLiteral("Writing canonical tags & fetching cover art…");
    m_statusMessage = m_taggingStage;
    emit stateChanged();

    QStringList args = {QStringLiteral("tag-apply"), QStringLiteral("--plan"), m_planJsonPath,
                        QStringLiteral("--confirm"), QStringLiteral("--fetch-cover")};
    if (m_renameFilesOnApply)
        args << QStringLiteral("--rename-files");
    args << QStringLiteral("--json");

    runCoreJson(args,
                [this](const QJsonDocument &doc, const QString &err) {
                    m_applyTagsActive = false;
                    m_taggingStage.clear();
                    if (!err.isEmpty()) {
                        m_statusMessage = cleanHumanMessage(err);
                        return;
                    }
                    const QJsonObject obj = doc.object();
                    m_lastBackupPath = obj.value(QStringLiteral("backup_path")).toString();
                    const int applied = obj.value(QStringLiteral("applied_files")).toInt();
                    const int renamed = obj.value(QStringLiteral("renamed_files")).toInt();
                    m_statusMessage = renamed > 0
                                          ? QStringLiteral("Applied tags to %1 file(s) (%2 renamed). Backup saved for undo.").arg(applied).arg(renamed)
                                          : QStringLiteral("Applied tags to %1 file(s). Backup saved for undo.").arg(applied);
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
    static const QStringList layouts = {
        QStringLiteral("by-artist-album"), QStringLiteral("by-album"), QStringLiteral("flat")
    };
    const int idx = layouts.indexOf(m_usbLayout);
    m_usbLayout = layouts[(idx + 1) % layouts.size()];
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
                        row[QStringLiteral("hasCover")] = e.value(QStringLiteral("has_cover")).toBool(false);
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
                    const int copied = obj.value(QStringLiteral("copied_files")).toInt();
                    const int embedded = obj.value(QStringLiteral("covers_embedded")).toInt();
                    const int existing = obj.value(QStringLiteral("covers_already_present")).toInt();
                    m_statusMessage = QStringLiteral("Exported %1 track(s) to %2 (%3 covers ok, %4 embedded)")
                                          .arg(copied)
                                          .arg(obj.value(QStringLiteral("dest_dir")).toString())
                                          .arg(existing)
                                          .arg(embedded);
                });
}

void Backend::refreshUsbDevices() {
    runCoreJson({QStringLiteral("usb-devices"), QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    if (!err.isEmpty()) {
                        m_usbDevices.clear();
                        m_statusMessage = cleanHumanMessage(err);
                        return;
                    }
                    QVariantList list;
                    for (const QJsonValue &v : doc.object().value(QStringLiteral("devices")).toArray()) {
                        const QJsonObject d = v.toObject();
                        QStringList mps;
                        for (const QJsonValue &mv : d.value(QStringLiteral("mountpoints")).toArray()) {
                            const QString s = mv.toString().trimmed();
                            if (!s.isEmpty())
                                mps.append(s);
                        }
                        QVariantMap row;
                        row[QStringLiteral("device")] = d.value(QStringLiteral("device")).toString();
                        row[QStringLiteral("model")] = d.value(QStringLiteral("model")).toString();
                        row[QStringLiteral("size")] = d.value(QStringLiteral("size")).toString();
                        row[QStringLiteral("fstype")] = d.value(QStringLiteral("fstype")).toString(QStringLiteral("unknown"));
                        row[QStringLiteral("label")] = d.value(QStringLiteral("label")).toString();
                        row[QStringLiteral("mountpoint")] = mps.isEmpty() ? QStringLiteral("unmounted") : mps.join(QStringLiteral(", "));
                        list.append(row);
                    }
                    m_usbDevices = list;
                });
}

void Backend::formatUsbExfat(const QString &device, const QString &label) {
    const QString dev = device.trimmed();
    const QString lbl = label.trimmed().isEmpty() ? QStringLiteral("CHEVELLE") : label.trimmed();
    if (dev.isEmpty())
        return;

    m_statusMessage = QStringLiteral("Formatting %1 as exFAT...").arg(dev);
    emit stateChanged();

    runCoreJson({QStringLiteral("format-usb"), QStringLiteral("--device"), dev,
                 QStringLiteral("--label"), lbl, QStringLiteral("--confirm"), QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    if (!err.isEmpty()) {
                        m_statusMessage = cleanHumanMessage(err);
                        return;
                    }
                    const QJsonObject obj = doc.object();
                    m_statusMessage = QStringLiteral("Formatted %1 (%2) as exFAT (label: %3)")
                                          .arg(obj.value(QStringLiteral("device")).toString())
                                          .arg(obj.value(QStringLiteral("size")).toString())
                                          .arg(obj.value(QStringLiteral("label")).toString());
                    refreshUsbDevices();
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
                    if (prefs.contains(QStringLiteral("ai_enabled")))
                        m_configAiEnabled = prefs.value(QStringLiteral("ai_enabled")).toBool(false);
                    const QString aiProv = prefs.value(QStringLiteral("ai_provider")).toString();
                    if (!aiProv.isEmpty())
                        m_configAiProvider = aiProv;
                    m_configAiBaseUrl = prefs.value(QStringLiteral("ai_base_url")).toString();
                    m_configAiModel = prefs.value(QStringLiteral("ai_model")).toString();
                    m_configAiApiKey = prefs.value(QStringLiteral("ai_api_key")).toString();
                    m_configAiAcpCommand = prefs.value(QStringLiteral("ai_acp_command")).toString();
                    if (m_discoveredAiProviders.isEmpty())
                        discoverAiProviders();
                });
}

void Backend::discoverAiProviders() {
    runCoreJson({QStringLiteral("ai-discover"), QStringLiteral("--json")},
                [this](const QJsonDocument &doc, const QString &err) {
                    if (!err.isEmpty())
                        return;
                    QVariantList list;
                    for (const QJsonValue &v : doc.object().value(QStringLiteral("providers")).toArray()) {
                        const QJsonObject p = v.toObject();
                        QVariantMap row;
                        const QString id = p.value(QStringLiteral("id")).toString();
                        const QString label = p.value(QStringLiteral("label")).toString();
                        const QString kind = p.value(QStringLiteral("kind")).toString();
                        const bool installed = p.value(QStringLiteral("installed")).toBool(false);
                        row[QStringLiteral("id")] = id;
                        row[QStringLiteral("label")] = label;
                        row[QStringLiteral("displayLabel")] =
                            (kind == QLatin1String("api"))
                                ? label
                                : (installed ? (label + QStringLiteral(" [Installed]"))
                                             : (label + QStringLiteral(" [Not installed]")));
                        row[QStringLiteral("kind")] = kind;
                        row[QStringLiteral("installed")] = installed;
                        row[QStringLiteral("binaryPath")] = p.value(QStringLiteral("binary_path")).toString();
                        row[QStringLiteral("needsApiKey")] = p.value(QStringLiteral("needs_api_key")).toBool(false);
                        row[QStringLiteral("needsBaseUrl")] = p.value(QStringLiteral("needs_base_url")).toBool(false);

                        QVariantList models;
                        for (const QJsonValue &mv : p.value(QStringLiteral("models")).toArray()) {
                            const QJsonObject m = mv.toObject();
                            QVariantMap mrow;
                            mrow[QStringLiteral("id")] = m.value(QStringLiteral("id")).toString();
                            mrow[QStringLiteral("label")] = m.value(QStringLiteral("label")).toString();
                            models.append(mrow);
                        }
                        row[QStringLiteral("models")] = models;
                        list.append(row);
                    }
                    m_discoveredAiProviders = list;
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
    m_configAiEnabled = values.value(QStringLiteral("ai_enabled"), m_configAiEnabled).toBool();
    m_configAiProvider = values.value(QStringLiteral("ai_provider"), m_configAiProvider).toString().trimmed();
    if (m_configAiProvider.isEmpty())
        m_configAiProvider = QStringLiteral("none");
    m_configAiBaseUrl = values.value(QStringLiteral("ai_base_url"), m_configAiBaseUrl).toString().trimmed();
    m_configAiModel = values.value(QStringLiteral("ai_model"), m_configAiModel).toString().trimmed();
    m_configAiApiKey = values.value(QStringLiteral("ai_api_key"), m_configAiApiKey).toString().trimmed();
    m_configAiAcpCommand = values.value(QStringLiteral("ai_acp_command"), m_configAiAcpCommand).toString().trimmed();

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
    payload[QStringLiteral("ai_enabled")] = m_configAiEnabled;
    payload[QStringLiteral("ai_provider")] = m_configAiProvider;
    payload[QStringLiteral("ai_base_url")] = m_configAiBaseUrl.isEmpty() ? QJsonValue(QJsonValue::Null) : QJsonValue(m_configAiBaseUrl);
    payload[QStringLiteral("ai_model")] = m_configAiModel.isEmpty() ? QJsonValue(QJsonValue::Null) : QJsonValue(m_configAiModel);
    payload[QStringLiteral("ai_api_key")] = m_configAiApiKey.isEmpty() ? QJsonValue(QJsonValue::Null) : QJsonValue(m_configAiApiKey);
    payload[QStringLiteral("ai_acp_command")] = m_configAiAcpCommand.isEmpty() ? QJsonValue(QJsonValue::Null) : QJsonValue(m_configAiAcpCommand);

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
