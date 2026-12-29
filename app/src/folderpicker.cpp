#include "folderpicker.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusObjectPath>
#include <QDBusPendingCall>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDir>
#include <QUrl>
#include <QUuid>

namespace {

constexpr auto PORTAL_SERVICE = "org.freedesktop.portal.Desktop";
constexpr auto PORTAL_PATH = "/org/freedesktop/portal/desktop";
constexpr auto FILE_CHOOSER_IFACE = "org.freedesktop.portal.FileChooser";
constexpr auto REQUEST_IFACE = "org.freedesktop.portal.Request";

} // namespace

void PortalFolderPicker::pickDirectory(const QString &title,
                                       const QString &startDir,
                                       std::function<void(const QString &path, const QString &error)> onResult) {
    auto bus = QDBusConnection::sessionBus();
    if (!bus.isConnected()) {
        onResult(QString(), QStringLiteral("D-Bus session bus unavailable; cannot open native folder picker."));
        return;
    }

    if (!m_activeRequestPath.isEmpty()) {
        bus.disconnect(QString::fromLatin1(PORTAL_SERVICE), m_activeRequestPath,
                       QString::fromLatin1(REQUEST_IFACE), QStringLiteral("Response"),
                       this, SLOT(onPortalResponse(uint,QVariantMap)));
        m_activeRequestPath.clear();
    }

    const QString token = QStringLiteral("chevelle_%1")
                              .arg(QUuid::createUuid().toString(QUuid::Id128).left(12));

    QVariantMap options;
    options.insert(QStringLiteral("handle_token"), token);
    options.insert(QStringLiteral("directory"), true);
    options.insert(QStringLiteral("modal"), true);
    if (!startDir.isEmpty() && QDir(startDir).exists()) {
        QByteArray folderBytes = startDir.toUtf8();
        folderBytes.append('\0');
        options.insert(QStringLiteral("current_folder"), folderBytes);
    }

    m_pendingCallback = std::move(onResult);

    // Pre-compute expected request path so we connect before the portal emits Response.
    QString senderName = bus.baseService();
    senderName.remove(0, 1); // strip leading ':'
    senderName.replace('.', '_');
    m_activeRequestPath = QStringLiteral("/org/freedesktop/portal/desktop/request/%1/%2")
                              .arg(senderName, token);

    bus.connect(QString::fromLatin1(PORTAL_SERVICE), m_activeRequestPath,
                QString::fromLatin1(REQUEST_IFACE), QStringLiteral("Response"),
                this, SLOT(onPortalResponse(uint,QVariantMap)));

    QDBusMessage msg = QDBusMessage::createMethodCall(
        QString::fromLatin1(PORTAL_SERVICE),
        QString::fromLatin1(PORTAL_PATH),
        QString::fromLatin1(FILE_CHOOSER_IFACE),
        QStringLiteral("OpenFile"));
    msg << QString() << title << options;

    auto *watcher = new QDBusPendingCallWatcher(bus.asyncCall(msg), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, watcher] {
        QDBusPendingReply<QDBusObjectPath> reply = *watcher;
        watcher->deleteLater();
        if (reply.isError()) {
            auto bus = QDBusConnection::sessionBus();
            if (!m_activeRequestPath.isEmpty()) {
                bus.disconnect(QString::fromLatin1(PORTAL_SERVICE), m_activeRequestPath,
                               QString::fromLatin1(REQUEST_IFACE), QStringLiteral("Response"),
                               this, SLOT(onPortalResponse(uint,QVariantMap)));
                m_activeRequestPath.clear();
            }
            if (auto cb = std::exchange(m_pendingCallback, nullptr))
                cb(QString(), QStringLiteral("Native folder picker unavailable: %1").arg(reply.error().message()));
            return;
        }

        const QString returnedPath = reply.value().path();
        if (returnedPath != m_activeRequestPath) {
            auto bus = QDBusConnection::sessionBus();
            bus.disconnect(QString::fromLatin1(PORTAL_SERVICE), m_activeRequestPath,
                           QString::fromLatin1(REQUEST_IFACE), QStringLiteral("Response"),
                           this, SLOT(onPortalResponse(uint,QVariantMap)));
            m_activeRequestPath = returnedPath;
            bus.connect(QString::fromLatin1(PORTAL_SERVICE), m_activeRequestPath,
                        QString::fromLatin1(REQUEST_IFACE), QStringLiteral("Response"),
                        this, SLOT(onPortalResponse(uint,QVariantMap)));
        }
    });
}

void PortalFolderPicker::onPortalResponse(uint response, const QVariantMap &results) {
    auto bus = QDBusConnection::sessionBus();
    if (!m_activeRequestPath.isEmpty()) {
        bus.disconnect(QString::fromLatin1(PORTAL_SERVICE), m_activeRequestPath,
                       QString::fromLatin1(REQUEST_IFACE), QStringLiteral("Response"),
                       this, SLOT(onPortalResponse(uint,QVariantMap)));
        m_activeRequestPath.clear();
    }

    auto cb = std::exchange(m_pendingCallback, nullptr);
    if (!cb)
        return;

    // 0 = accepted, 1 = cancelled by user, 2 = ended/error
    if (response != 0) {
        cb(QString(), QString());
        return;
    }

    const QStringList uris = results.value(QStringLiteral("uris")).toStringList();
    if (uris.isEmpty()) {
        cb(QString(), QString());
        return;
    }

    const QUrl url(uris.first());
    const QString localPath = url.isLocalFile() ? url.toLocalFile() : uris.first();
    cb(localPath, QString());
}
