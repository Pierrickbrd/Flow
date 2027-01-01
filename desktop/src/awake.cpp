#include "awake.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingReply>

using namespace Qt::StringLiterals;

namespace {

// The one GNOME, KDE and the others all answer.
QDBusMessage screenSaver(const QString &method)
{
    return QDBusMessage::createMethodCall(u"org.freedesktop.ScreenSaver"_s,
                                          u"/org/freedesktop/ScreenSaver"_s,
                                          u"org.freedesktop.ScreenSaver"_s, method);
}

} // namespace

void Awake::setOn(bool on)
{
    if (m_on == on)
        return;
    m_on = on;
    emit onChanged();
    if (m_on && !m_asking && !m_cookie.has_value())
        ask();
    else if (!m_on && m_cookie.has_value())
        release();
}

void Awake::ask()
{
    m_asking = true;
    QDBusMessage message = screenSaver(u"Inhibit"_s);
    message << u"Flow"_s << tr("Lecture d’une vidéo");
    auto *watcher = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(message), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, watcher] {
        watcher->deleteLater();
        m_asking = false;
        const QDBusPendingReply<uint> reply = *watcher;
        if (reply.isError())
            return;
        m_cookie = reply.value();
        // Paused before the desktop answered.
        if (!m_on)
            release();
    });
}

void Awake::release()
{
    QDBusMessage message = screenSaver(u"UnInhibit"_s);
    message << *m_cookie;
    m_cookie.reset();
    QDBusConnection::sessionBus().asyncCall(message);
}
