#pragma once

#include <QObject>
#include <QString>
#include <QVariantMap>
#include <functional>

/// Abstract directory picker so offscreen QtTests can inject a fake without blocking on native dialogs.
class FolderPicker : public QObject {
    Q_OBJECT

public:
    explicit FolderPicker(QObject *parent = nullptr) : QObject(parent) {}
    ~FolderPicker() override = default;

    /// Open a native directory chooser asynchronously. Calls `onResult` with the chosen local path
    /// (empty string if cancelled) and an optional error message.
    virtual void pickDirectory(const QString &title,
                               const QString &startDir,
                               std::function<void(const QString &path, const QString &error)> onResult) = 0;
};

/// Native Wayland/Omarchy folder chooser over xdg-desktop-portal (`org.freedesktop.portal.FileChooser`).
class PortalFolderPicker : public FolderPicker {
    Q_OBJECT

public:
    explicit PortalFolderPicker(QObject *parent = nullptr) : FolderPicker(parent) {}

    void pickDirectory(const QString &title,
                       const QString &startDir,
                       std::function<void(const QString &path, const QString &error)> onResult) override;

private slots:
    void onPortalResponse(uint response, const QVariantMap &results);

private:
    QString m_activeRequestPath;
    std::function<void(const QString &, const QString &)> m_pendingCallback;
};
