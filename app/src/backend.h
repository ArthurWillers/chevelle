#pragma once

#include <QEventLoopLocker>
#include <QJsonDocument>
#include <QObject>
#include <QProcess>
#include <QString>
#include <QStringList>
#include <QTemporaryDir>
#include <QVariantList>
#include <functional>

class Backend : public QObject {
    Q_OBJECT
    Q_PROPERTY(QString folderPath READ folderPath NOTIFY stateChanged)
    Q_PROPERTY(bool busy READ busy NOTIFY stateChanged)
    Q_PROPERTY(QString statusMessage READ statusMessage NOTIFY stateChanged)
    Q_PROPERTY(QString splitMode READ splitMode NOTIFY stateChanged)
    Q_PROPERTY(QVariantList tracks READ tracks NOTIFY stateChanged)
    Q_PROPERTY(QVariantList discs READ discs NOTIFY stateChanged)
    Q_PROPERTY(QVariantList drives READ drives NOTIFY stateChanged)
    Q_PROPERTY(bool hasLocalDrive READ hasLocalDrive NOTIFY stateChanged)
    Q_PROPERTY(QString primaryDrive READ primaryDrive NOTIFY stateChanged)
    Q_PROPERTY(QString identifyDecision READ identifyDecision NOTIFY stateChanged)
    Q_PROPERTY(QString identifyReason READ identifyReason NOTIFY stateChanged)
    Q_PROPERTY(QVariantList candidates READ candidates NOTIFY stateChanged)
    Q_PROPERTY(QVariantList tagPreview READ tagPreview NOTIFY stateChanged)
    Q_PROPERTY(QStringList unmatchedFiles READ unmatchedFiles NOTIFY stateChanged)
    Q_PROPERTY(QStringList missingTracks READ missingTracks NOTIFY stateChanged)
    Q_PROPERTY(QString coverUrl READ coverUrl NOTIFY stateChanged)
    Q_PROPERTY(QString albumTitle READ albumTitle NOTIFY stateChanged)
    Q_PROPERTY(QString albumArtist READ albumArtist NOTIFY stateChanged)
    Q_PROPERTY(QString albumYear READ albumYear NOTIFY stateChanged)
    Q_PROPERTY(bool canApplyTags READ canApplyTags NOTIFY stateChanged)
    Q_PROPERTY(bool canUndoTags READ canUndoTags NOTIFY stateChanged)
    Q_PROPERTY(QString downloadTitle READ downloadTitle NOTIFY stateChanged)
    Q_PROPERTY(QString downloadFormat READ downloadFormat NOTIFY stateChanged)
    Q_PROPERTY(QString downloadDest READ downloadDest NOTIFY stateChanged)
    Q_PROPERTY(QVariantList downloadItems READ downloadItems NOTIFY stateChanged)
    Q_PROPERTY(QString downloadDoneDir READ downloadDoneDir NOTIFY stateChanged)
    Q_PROPERTY(QString downloadError READ downloadError NOTIFY stateChanged)

public:
    explicit Backend(QObject *parent = nullptr);

    QString folderPath() const { return m_folderPath; }
    bool busy() const { return m_runningJobs > 0; }
    QString statusMessage() const { return m_statusMessage; }
    QString splitMode() const { return m_splitMode; }
    QVariantList tracks() const { return m_tracks; }
    QVariantList discs() const { return m_discs; }
    QVariantList drives() const { return m_drives; }
    bool hasLocalDrive() const { return !m_drives.isEmpty(); }
    QString primaryDrive() const;
    QString identifyDecision() const { return m_identifyDecision; }
    QString identifyReason() const { return m_identifyReason; }
    QVariantList candidates() const { return m_candidates; }
    QVariantList tagPreview() const { return m_tagPreview; }
    QStringList unmatchedFiles() const { return m_unmatchedFiles; }
    QStringList missingTracks() const { return m_missingTracks; }
    QString coverUrl() const { return m_coverUrl; }
    QString albumTitle() const { return m_albumTitle; }
    QString albumArtist() const { return m_albumArtist; }
    QString albumYear() const { return m_albumYear; }
    bool canApplyTags() const { return !m_planJsonPath.isEmpty() && !m_tagPreview.isEmpty(); }
    bool canUndoTags() const { return !m_lastBackupPath.isEmpty(); }
    QString downloadTitle() const { return m_downloadTitle; }
    QString downloadFormat() const { return m_downloadFormat; }
    QString downloadDest() const { return m_downloadDest; }
    QVariantList downloadItems() const { return m_downloadItems; }
    QString downloadDoneDir() const { return m_downloadDoneDir; }
    QString downloadError() const { return m_downloadError; }

    void setCoreBinary(const QString &binaryPath) { m_coreBinary = binaryPath; }
    QString coreBinary() const { return m_coreBinary; }

    Q_INVOKABLE void openFolder(const QString &path);
    Q_INVOKABLE void refreshDrives();
    Q_INVOKABLE void identifyCollection();
    Q_INVOKABLE void chooseCandidate(const QString &releaseMbid);
    Q_INVOKABLE void applyTags();
    Q_INVOKABLE void undoTags();
    Q_INVOKABLE void toggleSplitMode();
    Q_INVOKABLE void probeDownload(const QString &url);
    Q_INVOKABLE void toggleDownloadItem(int index);
    Q_INVOKABLE void cycleDownloadFormat();
    Q_INVOKABLE void startDownload(const QString &url, const QString &destDir);
    Q_INVOKABLE void openDownloadedInCollection();

signals:
    void stateChanged();

private:
    QString resolveCoreBinary() const;
    void runCoreJson(const QStringList &args, std::function<void(const QJsonDocument &, const QString &)> onDone);
    void planDiscs();
    void handleIdentifyResult(const QJsonDocument &doc, const QString &error);

    QString m_coreBinary;
    QTemporaryDir m_tempDir;
    int m_runningJobs = 0;

    QString m_folderPath;
    QString m_statusMessage;
    QString m_splitMode = QStringLiteral("sequential");
    QVariantList m_tracks;
    QVariantList m_discs;
    QVariantList m_drives;

    QString m_identifyDecision;
    QString m_identifyReason;
    QVariantList m_candidates;
    QVariantList m_tagPreview;
    QStringList m_unmatchedFiles;
    QStringList m_missingTracks;
    QString m_coverUrl;
    QString m_albumTitle;
    QString m_albumArtist;
    QString m_albumYear;
    QString m_planJsonPath;
    QString m_lastBackupPath;

    QString m_downloadTitle;
    QString m_downloadFormat = QStringLiteral("flac");
    QString m_downloadDest;
    QVariantList m_downloadItems;
    QString m_downloadDoneDir;
    QString m_downloadError;
};
