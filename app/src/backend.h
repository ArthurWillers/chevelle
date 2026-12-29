#pragma once

#include <QEventLoopLocker>
#include <QJsonDocument>
#include <QObject>
#include <QPointer>
#include <QProcess>
#include <QString>
#include <QStringList>
#include <QTemporaryDir>
#include <QVariantList>
#include <functional>

#include "folderpicker.h"

class Backend : public QObject {
    Q_OBJECT
    Q_PROPERTY(QString folderPath READ folderPath NOTIFY stateChanged)
    Q_PROPERTY(bool busy READ busy NOTIFY stateChanged)
    Q_PROPERTY(QString statusMessage READ statusMessage NOTIFY stateChanged)
    Q_PROPERTY(QString splitMode READ splitMode NOTIFY stateChanged)
    Q_PROPERTY(QVariantList tracks READ tracks NOTIFY stateChanged)
    Q_PROPERTY(QVariantList discs READ discs NOTIFY stateChanged)
    Q_PROPERTY(bool allDiscsExpanded READ allDiscsExpanded NOTIFY stateChanged)
    Q_PROPERTY(QVariantList drives READ drives NOTIFY stateChanged)
    Q_PROPERTY(bool hasLocalDrive READ hasLocalDrive NOTIFY stateChanged)
    Q_PROPERTY(QString primaryDrive READ primaryDrive NOTIFY stateChanged)
    Q_PROPERTY(bool hasFfmpeg READ hasFfmpeg CONSTANT)
    Q_PROPERTY(bool hasWodim READ hasWodim CONSTANT)
    Q_PROPERTY(bool hasFpcalc READ hasFpcalc CONSTANT)
    Q_PROPERTY(bool hasYtDlp READ hasYtDlp CONSTANT)
    Q_PROPERTY(QString identifyDecision READ identifyDecision NOTIFY stateChanged)
    Q_PROPERTY(QString identifyReason READ identifyReason NOTIFY stateChanged)
    Q_PROPERTY(QStringList identifyWarnings READ identifyWarnings NOTIFY stateChanged)
    Q_PROPERTY(bool identifyActive READ identifyActive NOTIFY stateChanged)
    Q_PROPERTY(bool applyTagsActive READ applyTagsActive NOTIFY stateChanged)
    Q_PROPERTY(QString taggingStage READ taggingStage NOTIFY stateChanged)
    Q_PROPERTY(QVariantList candidates READ candidates NOTIFY stateChanged)
    Q_PROPERTY(int focusedCandidateIndex READ focusedCandidateIndex NOTIFY stateChanged)
    Q_PROPERTY(bool previewingCandidate READ previewingCandidate NOTIFY stateChanged)
    Q_PROPERTY(QVariantList tagPreview READ tagPreview NOTIFY stateChanged)
    Q_PROPERTY(QStringList unmatchedFiles READ unmatchedFiles NOTIFY stateChanged)
    Q_PROPERTY(QStringList missingTracks READ missingTracks NOTIFY stateChanged)
    Q_PROPERTY(QString coverUrl READ coverUrl NOTIFY stateChanged)
    Q_PROPERTY(QString activeCoverUrl READ activeCoverUrl NOTIFY stateChanged)
    Q_PROPERTY(QString activeMusicBrainzUrl READ activeMusicBrainzUrl NOTIFY stateChanged)
    Q_PROPERTY(QString albumTitle READ albumTitle NOTIFY stateChanged)
    Q_PROPERTY(QString albumArtist READ albumArtist NOTIFY stateChanged)
    Q_PROPERTY(QString albumYear READ albumYear NOTIFY stateChanged)
    Q_PROPERTY(QString activeAlbumTitle READ activeAlbumTitle NOTIFY stateChanged)
    Q_PROPERTY(QString activeAlbumArtist READ activeAlbumArtist NOTIFY stateChanged)
    Q_PROPERTY(QString activeAlbumYear READ activeAlbumYear NOTIFY stateChanged)
    Q_PROPERTY(QString activeAlbumMeta READ activeAlbumMeta NOTIFY stateChanged)
    Q_PROPERTY(bool canApplyTags READ canApplyTags NOTIFY stateChanged)
    Q_PROPERTY(bool canUndoTags READ canUndoTags NOTIFY stateChanged)

    // Download section state (probe first -> select -> overall & per-track live progress)
    Q_PROPERTY(QString downloadTitle READ downloadTitle NOTIFY stateChanged)
    Q_PROPERTY(QString downloadFormat READ downloadFormat NOTIFY stateChanged)
    Q_PROPERTY(QString downloadDest READ downloadDest NOTIFY stateChanged)
    Q_PROPERTY(bool forceRedownload READ forceRedownload NOTIFY stateChanged)
    Q_PROPERTY(bool createPlaylistSubfolder READ createPlaylistSubfolder NOTIFY stateChanged)
    Q_PROPERTY(QVariantList downloadItems READ downloadItems NOTIFY stateChanged)
    Q_PROPERTY(int downloadSelectedCount READ downloadSelectedCount NOTIFY stateChanged)
    Q_PROPERTY(bool allDownloadItemsSelected READ allDownloadItemsSelected NOTIFY stateChanged)
    Q_PROPERTY(bool canStartDownload READ canStartDownload NOTIFY stateChanged)
    Q_PROPERTY(bool downloadActive READ downloadActive NOTIFY stateChanged)
    Q_PROPERTY(double downloadOverallPercent READ downloadOverallPercent NOTIFY stateChanged)
    Q_PROPERTY(int downloadCurrentItem READ downloadCurrentItem NOTIFY stateChanged)
    Q_PROPERTY(int downloadTotalItems READ downloadTotalItems NOTIFY stateChanged)
    Q_PROPERTY(QString downloadSpeed READ downloadSpeed NOTIFY stateChanged)
    Q_PROPERTY(QString downloadEta READ downloadEta NOTIFY stateChanged)
    Q_PROPERTY(QString downloadDoneDir READ downloadDoneDir NOTIFY stateChanged)
    Q_PROPERTY(QString downloadError READ downloadError NOTIFY stateChanged)

    // USB Pendrive organization state (inside Discs section)
    Q_PROPERTY(QString targetMedia READ targetMedia NOTIFY stateChanged)
    Q_PROPERTY(QString usbCapacity READ usbCapacity NOTIFY stateChanged)
    Q_PROPERTY(QString usbLayout READ usbLayout NOTIFY stateChanged)
    Q_PROPERTY(QVariantList usbEntries READ usbEntries NOTIFY stateChanged)
    Q_PROPERTY(double usbTotalMb READ usbTotalMb NOTIFY stateChanged)
    Q_PROPERTY(bool usbFits READ usbFits NOTIFY stateChanged)
    Q_PROPERTY(QString usbDest READ usbDest NOTIFY stateChanged)

    // Unified Settings (Section 5) backed by `chevelle config-get` / `config-set --stdin`
    Q_PROPERTY(QString configSourcePath READ configSourcePath NOTIFY stateChanged)
    Q_PROPERTY(QString configAcoustIdKey READ configAcoustIdKey NOTIFY stateChanged)
    Q_PROPERTY(bool hasAcoustIdKey READ hasAcoustIdKey NOTIFY stateChanged)
    Q_PROPERTY(QString configDownloadQuality READ configDownloadQuality NOTIFY stateChanged)
    Q_PROPERTY(bool configSkipExisting READ configSkipExisting NOTIFY stateChanged)
    Q_PROPERTY(QString configCookiesBrowser READ configCookiesBrowser NOTIFY stateChanged)
    Q_PROPERTY(QString configBurnDevice READ configBurnDevice NOTIFY stateChanged)
    Q_PROPERTY(int configBurnSpeed READ configBurnSpeed NOTIFY stateChanged)
    Q_PROPERTY(bool configBurnEject READ configBurnEject NOTIFY stateChanged)
    Q_PROPERTY(bool configNormalizeAudio READ configNormalizeAudio NOTIFY stateChanged)
    Q_PROPERTY(bool configCdText READ configCdText NOTIFY stateChanged)
    Q_PROPERTY(bool configVerifyAfterBurn READ configVerifyAfterBurn NOTIFY stateChanged)
    Q_PROPERTY(QString configFeedback READ configFeedback NOTIFY stateChanged)

public:
    explicit Backend(QObject *parent = nullptr);
    ~Backend() override;

    QString folderPath() const { return m_folderPath; }
    bool busy() const { return m_runningJobs > 0; }
    QString statusMessage() const { return m_statusMessage; }
    QString splitMode() const { return m_splitMode; }
    QVariantList tracks() const { return m_tracks; }
    QVariantList discs() const { return m_discs; }
    bool allDiscsExpanded() const;
    QVariantList drives() const { return m_drives; }
    bool hasLocalDrive() const { return !m_drives.isEmpty(); }
    QString primaryDrive() const;
    bool hasFfmpeg() const { return m_hasFfmpeg; }
    bool hasWodim() const { return m_hasWodim; }
    bool hasFpcalc() const { return m_hasFpcalc; }
    bool hasYtDlp() const { return m_hasYtDlp; }
    QString identifyDecision() const { return m_identifyDecision; }
    QString identifyReason() const { return m_identifyReason; }
    QStringList identifyWarnings() const { return m_identifyWarnings; }
    bool identifyActive() const { return m_identifyActive; }
    bool applyTagsActive() const { return m_applyTagsActive; }
    QString taggingStage() const { return m_taggingStage; }
    QVariantList candidates() const { return m_candidates; }
    int focusedCandidateIndex() const { return m_focusedCandidateIndex; }
    bool previewingCandidate() const;
    QVariantList tagPreview() const { return m_tagPreview; }
    QStringList unmatchedFiles() const { return m_unmatchedFiles; }
    QStringList missingTracks() const { return m_missingTracks; }
    QString coverUrl() const { return m_coverUrl; }
    QString activeCoverUrl() const;
    QString activeMusicBrainzUrl() const;
    QString albumTitle() const { return m_albumTitle; }
    QString albumArtist() const { return m_albumArtist; }
    QString albumYear() const { return m_albumYear; }
    QString activeAlbumTitle() const;
    QString activeAlbumArtist() const;
    QString activeAlbumYear() const;
    QString activeAlbumMeta() const;
    bool canApplyTags() const { return !m_planJsonPath.isEmpty() && !m_tagPreview.isEmpty(); }
    bool canUndoTags() const { return !m_lastBackupPath.isEmpty(); }

    QString downloadTitle() const { return m_downloadTitle; }
    QString downloadFormat() const { return m_downloadFormat; }
    QString downloadDest() const { return m_downloadDest; }
    bool forceRedownload() const { return m_forceRedownload; }
    bool createPlaylistSubfolder() const { return m_createPlaylistSubfolder; }
    QVariantList downloadItems() const { return m_downloadItems; }
    int downloadSelectedCount() const;
    bool allDownloadItemsSelected() const;
    bool canStartDownload() const { return !m_downloadItems.isEmpty() && downloadSelectedCount() > 0 && !m_downloadActive && !busy(); }
    bool downloadActive() const { return m_downloadActive; }
    double downloadOverallPercent() const { return m_downloadOverallPercent; }
    int downloadCurrentItem() const { return m_downloadCurrentItem; }
    int downloadTotalItems() const { return m_downloadTotalItems; }
    QString downloadSpeed() const { return m_downloadSpeed; }
    QString downloadEta() const { return m_downloadEta; }
    QString downloadDoneDir() const { return m_downloadDoneDir; }
    QString downloadError() const { return m_downloadError; }

    QString targetMedia() const { return m_targetMedia; }
    QString usbCapacity() const { return m_usbCapacity; }
    QString usbLayout() const { return m_usbLayout; }
    QVariantList usbEntries() const { return m_usbEntries; }
    double usbTotalMb() const { return m_usbTotalMb; }
    bool usbFits() const { return m_usbFits; }
    QString usbDest() const { return m_usbDest; }

    QString configSourcePath() const { return m_configSourcePath; }
    QString configAcoustIdKey() const { return m_configAcoustIdKey; }
    bool hasAcoustIdKey() const { return !m_configAcoustIdKey.trimmed().isEmpty(); }
    QString configDownloadQuality() const { return m_configDownloadQuality; }
    bool configSkipExisting() const { return m_configSkipExisting; }
    QString configCookiesBrowser() const { return m_configCookiesBrowser; }
    QString configBurnDevice() const { return m_configBurnDevice; }
    int configBurnSpeed() const { return m_configBurnSpeed; }
    bool configBurnEject() const { return m_configBurnEject; }
    bool configNormalizeAudio() const { return m_configNormalizeAudio; }
    bool configCdText() const { return m_configCdText; }
    bool configVerifyAfterBurn() const { return m_configVerifyAfterBurn; }
    QString configFeedback() const { return m_configFeedback; }

    void setCoreBinary(const QString &binaryPath) { m_coreBinary = binaryPath; }
    QString coreBinary() const { return m_coreBinary; }
    void setFolderPicker(FolderPicker *picker) { m_folderPicker = picker; }

    Q_INVOKABLE void openFolder(const QString &path);
    Q_INVOKABLE void pickCollectionFolder();
    Q_INVOKABLE void pickDownloadFolder();
    Q_INVOKABLE void pickUsbFolder();
    Q_INVOKABLE void refreshDrives();
    Q_INVOKABLE void identifyCollection();
    Q_INVOKABLE void focusCandidate(int index);
    Q_INVOKABLE void chooseCandidate(const QString &releaseMbid);
    Q_INVOKABLE void applyTags();
    Q_INVOKABLE void undoTags();
    Q_INVOKABLE void toggleSplitMode();
    Q_INVOKABLE void toggleDiscExpanded(int discId);
    Q_INVOKABLE void setAllDiscsExpanded(bool expanded);
    Q_INVOKABLE void probeDownload(const QString &url, const QString &destDir = QString());
    Q_INVOKABLE void toggleDownloadItem(int index);
    Q_INVOKABLE void selectAllDownloadItems(bool selected);
    Q_INVOKABLE void cycleDownloadFormat();
    Q_INVOKABLE void toggleForceRedownload();
    Q_INVOKABLE void togglePlaylistSubfolder();
    Q_INVOKABLE void startDownload(const QString &url, const QString &destDir);
    Q_INVOKABLE void cancelDownload();
    Q_INVOKABLE void openDownloadedInCollection();
    Q_INVOKABLE void toggleTargetMedia();
    Q_INVOKABLE void cycleUsbCapacity();
    Q_INVOKABLE void toggleUsbLayout();
    Q_INVOKABLE void exportUsb(const QString &destDir);
    Q_INVOKABLE void loadConfig();
    Q_INVOKABLE void saveConfig(const QVariantMap &values);
    Q_INVOKABLE void pickConfigSourceFolder();
    Q_INVOKABLE void shutdownProcesses();

signals:
    void stateChanged();

private:
    QString resolveCoreBinary() const;
    void runCoreJson(const QStringList &args, std::function<void(const QJsonDocument &, const QString &)> onDone);
    void planDiscs();
    void planUsb();
    void handleIdentifyResult(const QJsonDocument &doc, const QString &error);
    void handleDownloadProgressEvent(const QJsonObject &obj);
    void trackProcess(QProcess *proc);

    QString m_coreBinary;
    QPointer<FolderPicker> m_folderPicker;
    QTemporaryDir m_tempDir;
    int m_runningJobs = 0;

    bool m_hasFfmpeg = false;
    bool m_hasWodim = false;
    bool m_hasFpcalc = false;
    bool m_hasYtDlp = false;

    QString m_folderPath;
    QString m_statusMessage;
    QString m_splitMode = QStringLiteral("sequential");
    QVariantList m_tracks;
    QVariantList m_discs;
    QVariantList m_drives;

    QString m_identifyDecision;
    QString m_identifyReason;
    QStringList m_identifyWarnings;
    bool m_identifyActive = false;
    bool m_applyTagsActive = false;
    QString m_taggingStage;
    QVariantList m_candidates;
    int m_focusedCandidateIndex = -1;
    QVariantList m_tagPreview;
    QStringList m_unmatchedFiles;
    QStringList m_missingTracks;
    QString m_coverUrl;
    QString m_musicBrainzUrl;
    QString m_albumTitle;
    QString m_albumArtist;
    QString m_albumYear;
    QString m_albumMeta;
    QString m_planJsonPath;
    QString m_lastBackupPath;

    QString m_downloadTitle;
    bool m_downloadIsPlaylist = false;
    QString m_downloadFormat = QStringLiteral("mp3");
    QString m_downloadDest;
    bool m_forceRedownload = false;
    bool m_createPlaylistSubfolder = true;
    QVariantList m_downloadItems;
    bool m_downloadActive = false;
    double m_downloadOverallPercent = 0.0;
    int m_downloadCurrentItem = 0;
    int m_downloadTotalItems = 0;
    QString m_downloadSpeed;
    QString m_downloadEta;
    QString m_downloadDoneDir;
    QString m_downloadError;
    QPointer<QProcess> m_downloadProcess;
    QList<QPointer<QProcess>> m_activeProcesses;
    QByteArray m_downloadStdoutBuf;

    QString m_targetMedia = QStringLiteral("cd");
    QString m_usbCapacity = QStringLiteral("8gb");
    QString m_usbLayout = QStringLiteral("flat");
    QVariantList m_usbEntries;
    double m_usbTotalMb = 0.0;
    bool m_usbFits = true;
    QString m_usbDest;

    QString m_configSourcePath;
    QString m_configAcoustIdKey;
    QString m_configDownloadQuality = QStringLiteral("320k");
    bool m_configSkipExisting = true;
    QString m_configCookiesBrowser;
    QString m_configBurnDevice = QStringLiteral("/dev/sr0");
    int m_configBurnSpeed = 4;
    bool m_configBurnEject = true;
    bool m_configNormalizeAudio = false;
    bool m_configCdText = true;
    bool m_configVerifyAfterBurn = false;
    QString m_configFeedback;
};
