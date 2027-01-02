#pragma once

#include <QEventLoopLocker>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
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
    Q_PROPERTY(int identifyCurrent READ identifyCurrent NOTIFY stateChanged)
    Q_PROPERTY(int identifyTotal READ identifyTotal NOTIFY stateChanged)
    Q_PROPERTY(bool identifyPerTrackMode READ identifyPerTrackMode NOTIFY stateChanged)
    Q_PROPERTY(bool isMixedPlaylistHint READ isMixedPlaylistHint NOTIFY stateChanged)
    Q_PROPERTY(bool applyTagsActive READ applyTagsActive NOTIFY stateChanged)
    Q_PROPERTY(QString taggingStage READ taggingStage NOTIFY stateChanged)
    Q_PROPERTY(QVariantList candidates READ candidates NOTIFY stateChanged)
    Q_PROPERTY(int focusedCandidateIndex READ focusedCandidateIndex NOTIFY stateChanged)
    Q_PROPERTY(bool previewingCandidate READ previewingCandidate NOTIFY stateChanged)
    Q_PROPERTY(QVariantList tagPreview READ tagPreview NOTIFY stateChanged)
    Q_PROPERTY(QString previewGroupMode READ previewGroupMode NOTIFY stateChanged)
    Q_PROPERTY(QVariantList groupedTagPreview READ groupedTagPreview NOTIFY stateChanged)
    Q_PROPERTY(QVariantMap focusedPreviewTrack READ focusedPreviewTrack NOTIFY stateChanged)
    Q_PROPERTY(int tagPreviewSelectedCount READ tagPreviewSelectedCount NOTIFY stateChanged)
    Q_PROPERTY(bool allTagPreviewSelected READ allTagPreviewSelected NOTIFY stateChanged)
    Q_PROPERTY(int focusedPreviewIndex READ focusedPreviewIndex NOTIFY stateChanged)
    Q_PROPERTY(bool renameFilesOnApply READ renameFilesOnApply NOTIFY stateChanged)
    Q_PROPERTY(QStringList unmatchedFiles READ unmatchedFiles NOTIFY stateChanged)
    Q_PROPERTY(QVariantList unmatchedTrackRows READ unmatchedTrackRows NOTIFY stateChanged)
    Q_PROPERTY(QVariantList manualSearchResults READ manualSearchResults NOTIFY stateChanged)
    Q_PROPERTY(bool manualSearchBusy READ manualSearchBusy NOTIFY stateChanged)
    Q_PROPERTY(QString activeFixPath READ activeFixPath NOTIFY stateChanged)
    Q_PROPERTY(QString activeFixFile READ activeFixFile NOTIFY stateChanged)
    Q_PROPERTY(QString activeFixTitle READ activeFixTitle NOTIFY stateChanged)
    Q_PROPERTY(QString activeFixArtist READ activeFixArtist NOTIFY stateChanged)
    Q_PROPERTY(QString activeFixAlbum READ activeFixAlbum NOTIFY stateChanged)
    Q_PROPERTY(QString activeFixYear READ activeFixYear NOTIFY stateChanged)
    Q_PROPERTY(QString activeFixTrackNum READ activeFixTrackNum NOTIFY stateChanged)
    Q_PROPERTY(QString activeFixFilename READ activeFixFilename NOTIFY stateChanged)
    Q_PROPERTY(QStringList missingTracks READ missingTracks NOTIFY stateChanged)
    Q_PROPERTY(QString coverUrl READ coverUrl NOTIFY stateChanged)
    Q_PROPERTY(QString activeCoverUrl READ activeCoverUrl NOTIFY stateChanged)
    Q_PROPERTY(QString activeCoverSource READ activeCoverSource NOTIFY stateChanged)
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
    Q_PROPERTY(bool canUseAiAssist READ canUseAiAssist NOTIFY stateChanged)
    Q_PROPERTY(bool canVerifyWithAi READ canVerifyWithAi NOTIFY stateChanged)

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
    Q_PROPERTY(QVariantList usbDevices READ usbDevices NOTIFY stateChanged)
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
    Q_PROPERTY(bool configAiEnabled READ configAiEnabled NOTIFY stateChanged)
    Q_PROPERTY(QString configAiProvider READ configAiProvider NOTIFY stateChanged)
    Q_PROPERTY(QString configAiBaseUrl READ configAiBaseUrl NOTIFY stateChanged)
    Q_PROPERTY(QString configAiModel READ configAiModel NOTIFY stateChanged)
    Q_PROPERTY(QString configAiApiKey READ configAiApiKey NOTIFY stateChanged)
    Q_PROPERTY(QString configAiAcpCommand READ configAiAcpCommand NOTIFY stateChanged)
    Q_PROPERTY(QVariantList discoveredAiProviders READ discoveredAiProviders NOTIFY stateChanged)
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
    int identifyCurrent() const { return m_identifyCurrent; }
    int identifyTotal() const { return m_identifyTotal; }
    bool identifyPerTrackMode() const { return m_identifyPerTrackMode; }
    bool isMixedPlaylistHint() const;
    bool applyTagsActive() const { return m_applyTagsActive; }
    QString taggingStage() const { return m_taggingStage; }
    QVariantList candidates() const { return m_candidates; }
    int focusedCandidateIndex() const { return m_focusedCandidateIndex; }
    bool previewingCandidate() const;
    QVariantList tagPreview() const { return m_tagPreview; }
    QString previewGroupMode() const { return m_previewGroupMode; }
    QVariantList groupedTagPreview() const { return m_groupedTagPreview; }
    QVariantMap focusedPreviewTrack() const;
    int tagPreviewSelectedCount() const;
    bool allTagPreviewSelected() const;
    int focusedPreviewIndex() const { return m_focusedPreviewIndex; }
    bool renameFilesOnApply() const { return m_renameFilesOnApply; }
    QStringList unmatchedFiles() const { return m_unmatchedFiles; }
    QVariantList unmatchedTrackRows() const { return m_unmatchedTrackRows; }
    QVariantList manualSearchResults() const { return m_manualSearchResults; }
    bool manualSearchBusy() const { return m_manualSearchBusy; }
    QString activeFixPath() const { return m_activeFixPath; }
    QString activeFixFile() const { return m_activeFixFile; }
    QString activeFixTitle() const { return m_activeFixTitle; }
    QString activeFixArtist() const { return m_activeFixArtist; }
    QString activeFixAlbum() const { return m_activeFixAlbum; }
    QString activeFixYear() const { return m_activeFixYear; }
    QString activeFixTrackNum() const { return m_activeFixTrackNum; }
    QString activeFixFilename() const { return m_activeFixFilename; }
    QStringList missingTracks() const { return m_missingTracks; }
    QString coverUrl() const { return m_coverUrl; }
    QString activeCoverUrl() const;
    QString activeCoverSource() const;
    QString activeMusicBrainzUrl() const;
    QString albumTitle() const { return m_albumTitle; }
    QString albumArtist() const { return m_albumArtist; }
    QString albumYear() const { return m_albumYear; }
    QString activeAlbumTitle() const;
    QString activeAlbumArtist() const;
    QString activeAlbumYear() const;
    QString activeAlbumMeta() const;
    bool canApplyTags() const { return !m_filePlansJson.isEmpty() && tagPreviewSelectedCount() > 0; }
    bool canUndoTags() const { return !m_lastBackupPath.isEmpty(); }
    bool canUseAiAssist() const;
    bool canVerifyWithAi() const;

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
    QVariantList usbDevices() const { return m_usbDevices; }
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
    bool configAiEnabled() const { return m_configAiEnabled; }
    QString configAiProvider() const { return m_configAiProvider; }
    QString configAiBaseUrl() const { return m_configAiBaseUrl; }
    QString configAiModel() const { return m_configAiModel; }
    QString configAiApiKey() const { return m_configAiApiKey; }
    QString configAiAcpCommand() const { return m_configAiAcpCommand; }
    QVariantList discoveredAiProviders() const { return m_discoveredAiProviders; }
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
    Q_INVOKABLE void identifyPerTrack();
    Q_INVOKABLE void runAiAssist();
    Q_INVOKABLE void verifyMatchesWithAi();
    Q_INVOKABLE void focusCandidate(int index);
    Q_INVOKABLE void chooseCandidate(const QString &releaseMbid);
    Q_INVOKABLE void toggleTagPreviewItem(int index);
    Q_INVOKABLE void toggleTagPreviewGroup(const QString &groupKey);
    Q_INVOKABLE void setPreviewGroupMode(const QString &mode);
    Q_INVOKABLE void dismissIdentifyWarnings();
    Q_INVOKABLE void selectAllTagPreviewItems(bool selected);
    Q_INVOKABLE void focusTagPreviewItem(int index);
    Q_INVOKABLE void toggleRenameFilesOnApply();
    Q_INVOKABLE void openTrackFix(const QString &path);
    Q_INVOKABLE void searchTrackManual(const QString &query);
    Q_INVOKABLE void applyManualSearchResult(int resultIndex);
    Q_INVOKABLE void saveManualTrackEdit(const QString &title, const QString &artist, const QString &album,
                                           const QString &year, const QString &trackNum,
                                           const QString &proposedFilename);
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
    Q_INVOKABLE void refreshUsbDevices();
    Q_INVOKABLE void formatUsbExfat(const QString &device, const QString &label);
    Q_INVOKABLE void loadConfig();
    Q_INVOKABLE void discoverAiProviders();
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
    void handleIdentifyResult(const QJsonDocument &doc, const QString &error, bool merge = false);
    void startAiAssistProcess(const QStringList &args, int totalItems, const QString &initialStage);
    void rebuildTagPreview();
    bool writeFilteredPlanJson();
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
    int m_identifyCurrent = 0;
    int m_identifyTotal = 0;
    bool m_identifyPerTrackMode = false;
    bool m_applyTagsActive = false;
    QByteArray m_identifyStderrBuf;
    QStringList m_identifyStderrNonJson;
    QString m_taggingStage;
    QVariantList m_candidates;
    int m_focusedCandidateIndex = -1;
    QVariantList m_tagPreview;
    QString m_previewGroupMode = QStringLiteral("album");
    QVariantList m_groupedTagPreview;
    QJsonArray m_filePlansJson;
    QList<bool> m_filePlanSelected;
    QJsonObject m_currentPlanMeta;
    int m_focusedPreviewIndex = -1;
    bool m_renameFilesOnApply = false;
    QStringList m_unmatchedFiles;
    QStringList m_unmatchedFullPaths;
    QVariantList m_unmatchedTrackRows;
    QVariantList m_manualSearchResults;
    QJsonArray m_manualSearchResultsJson;
    bool m_manualSearchBusy = false;
    QString m_activeFixPath;
    QString m_activeFixFile;
    QString m_activeFixTitle;
    QString m_activeFixArtist;
    QString m_activeFixAlbum;
    QString m_activeFixYear;
    QString m_activeFixTrackNum;
    QString m_activeFixFilename;
    QStringList m_missingTracks;
    QString m_coverUrl;
    QString m_coverSource;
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
    QString m_usbLayout = QStringLiteral("by-artist-album");
    QVariantList m_usbEntries;
    QVariantList m_usbDevices;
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
    bool m_configAiEnabled = false;
    QString m_configAiProvider = QStringLiteral("none");
    QString m_configAiBaseUrl;
    QString m_configAiModel;
    QString m_configAiApiKey;
    QString m_configAiAcpCommand;
    QVariantList m_discoveredAiProviders;
    QString m_configFeedback;
};
