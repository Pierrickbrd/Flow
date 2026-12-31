#include "catalogue.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkProxy>
#include <QNetworkReply>
#include <QRegularExpression>

using namespace Qt::StringLiterals;

namespace {

constexpr qint64 maxAnswer = 8 * 1024 * 1024;

// Empty unless the whole address is a scheme, a host and at most a port.
QUrl serverFrom(const QString &address)
{
    QUrl url(address, QUrl::StrictMode);
    if (const bool accepted = (url.scheme() == u"http"_s || url.scheme() == u"https"_s)
        && !url.host().isEmpty() && url.userInfo().isEmpty()
        && (url.path().isEmpty() || url.path() == u"/"_s) && !url.hasQuery() && !url.hasFragment();
        !accepted)
        return {};
    url.setPath(QString());
    return url;
}

// The server's own words go into mpv: nothing but its identifiers may reach an address.
bool isIdentifier(const QString &id)
{
    static const QRegularExpression shape(QRegularExpression::anchoredPattern(u"[0-9a-f]{16}"_s));
    return shape.match(id).hasMatch();
}

} // namespace

Catalogue::Catalogue(QObject *parent, std::chrono::milliseconds timeout)
    : QObject(parent)
{
    m_deadline.setSingleShot(true);
    m_deadline.setInterval(timeout);
    connect(&m_deadline, &QTimer::timeout, this, [this] {
        drop();
        finish({}, {}, tr("Le serveur n’a pas répondu à temps."));
    });
    const QString address = qEnvironmentVariable("FLOW_SERVER");
    m_server = serverFrom(address.isEmpty() ? u"http://127.0.0.1:8482"_s : address);
    if (m_server.isEmpty())
        m_error = tr("FLOW_SERVER doit être http:// ou https://, un hôte et au plus un port.");
    // The server is on this network: a proxy would only see what is asked of it.
    m_network.setProxy(QNetworkProxy::NoProxy);
}

void Catalogue::reload()
{
    if (m_server.isEmpty())
        return;
    drop();
    QUrl url = m_server;
    url.setPath(u"/videos"_s);
    QNetworkRequest request(url);
    // A redirect would let whatever answers here send the application elsewhere.
    request.setAttribute(QNetworkRequest::RedirectPolicyAttribute,
                         QNetworkRequest::ManualRedirectPolicy);
    // As sent: the limit counts the bytes held, which a compressed answer would not.
    request.setRawHeader("Accept-Encoding", "identity");
    m_reply = m_network.get(request);
    // Without it Qt takes in all that is sent while this thread is busy. Above the limit, so
    // that passing it is seen.
    m_reply->setReadBufferSize(2 * maxAnswer);
    m_deadline.start();
    connect(m_reply, &QNetworkReply::readyRead, this, [this] {
        if (m_reply->bytesAvailable() > maxAnswer) {
            drop();
            finish({}, {}, tr("La réponse du serveur est trop grosse."));
        }
    });
    connect(m_reply, &QNetworkReply::finished, this, &Catalogue::read);
    if (!m_error.isEmpty()) {
        m_error.clear();
        emit errorChanged();
    }
    emit loadingChanged();
}

QUrl Catalogue::fileUrl(const QString &id) const
{
    if (m_server.isEmpty() || !isIdentifier(id))
        return {};
    QUrl url = m_server;
    url.setPath(u"/videos/%1/file"_s.arg(id));
    return url;
}

void Catalogue::read()
{
    const int status = m_reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
    const QNetworkReply::NetworkError failure = m_reply->error();
    const QString cause = m_reply->errorString();
    const QByteArray body = m_reply->readAll();
    drop();

    if (status == 403)
        return finish({}, {},
                      tr("Le serveur a refusé la demande : il répond à localhost ou à une adresse "
                         "IP, pas à un autre nom."));
    const QJsonObject answer = QJsonDocument::fromJson(body).object();
    if (status != 0 && status != 200) {
        // Cut: it goes on the screen.
        QString said = answer.value(u"error"_s).toString().left(300);
        if (!said.isEmpty() && said.back().isHighSurrogate())
            said.chop(1);
        if (said.isEmpty())
            said = tr("Le serveur a répondu %1.").arg(status);
        else if (status == 503)
            said = tr("Le serveur ne peut pas lire ses vidéos : %1").arg(said);
        return finish({}, {}, said);
    }
    if (failure != QNetworkReply::NoError)
        return finish({}, {}, tr("Le serveur est injoignable : %1").arg(cause));
    const QJsonValue listed = answer.value(u"videos"_s);
    if (!listed.isArray())
        return finish({}, {}, tr("La réponse du serveur est illisible."));

    QVariantList videos;
    const QJsonArray entries = listed.toArray();
    // Branches left out below: gcovr cannot read a range-for over a QJsonArray.
    for (const QJsonValue &entry : entries) { // GCOVR_EXCL_BR_LINE
        const QJsonObject video = entry.toObject();
        const QString id = video.value(u"id"_s).toString();
        const QJsonValue name = video.value(u"name"_s);
        if (!isIdentifier(id) || !name.isString())
            continue;
        videos.append(QVariantMap{{u"id"_s, id},
                                  {u"name"_s, name.toString()},
                                  {u"folder"_s, video.value(u"folder"_s).toString()}});
    }
    QStringList skipped;
    const QJsonArray folders = answer.value(u"skipped"_s).toArray();
    for (const QJsonValue &folder : folders) { // GCOVR_EXCL_BR_LINE
        if (folder.isString())
            skipped.append(folder.toString());
    }
    finish(videos, skipped, QString());
}

// Gives up the request under way, if any: nothing more is heard of it.
void Catalogue::drop()
{
    if (!m_reply)
        return;
    m_deadline.stop();
    m_reply->disconnect(this);
    m_reply->abort();
    m_reply->deleteLater();
    m_reply = nullptr;
}

void Catalogue::finish(const QVariantList &videos, const QStringList &skipped, const QString &error)
{
    m_videos = videos;
    m_skipped = skipped;
    m_error = error;
    emit videosChanged();
    emit errorChanged();
    emit loadingChanged();
}
