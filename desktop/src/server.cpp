#include "server.h"

#include <QJsonDocument>
#include <QJsonObject>
#include <QRegularExpression>
#include <QTimer>

using namespace Qt::StringLiterals;

namespace {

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

} // namespace

QUrl Server::address()
{
    const QString address = qEnvironmentVariable("FLOW_SERVER");
    return serverFrom(address.isEmpty() ? u"http://127.0.0.1:8482"_s : address);
}

QString Server::badAddress()
{
    return tr("FLOW_SERVER doit être http:// ou https://, un hôte et au plus un port.");
}

QString Server::unreachable()
{
    return tr("Le serveur ne répond pas : vérifie qu’il est allumé et sur le même réseau.");
}

// The server's own words go into mpv and into addresses: nothing but these shapes may.
bool Server::isIdentifier(const QString &id)
{
    static const QRegularExpression shape(QRegularExpression::anchoredPattern(u"[0-9a-f]{16}"_s));
    return shape.match(id).hasMatch();
}

bool Server::isWork(const QString &id)
{
    static const QRegularExpression shape(
        QRegularExpression::anchoredPattern(u"(movie|tv)-[0-9]+"_s));
    return shape.match(id).hasMatch();
}

QUrl Server::image(const QString &name)
{
    static const QRegularExpression shape(
        QRegularExpression::anchoredPattern(u"[A-Za-z0-9]{1,64}\\.(jpg|png)"_s));
    QUrl url = address();
    if (url.isEmpty() || !shape.match(name).hasMatch())
        return {};
    url.setPath(u"/images/"_s + name);
    return url;
}

QNetworkRequest Server::request(QUrl server, const QString &path, const Query &query)
{
    server.setPath(path);
    QStringList items;
    for (const auto &[name, value] : query)
        // Not QUrlQuery: it leaves a `+`, which the server reads as a space.
        items.append(name + u'=' + QString::fromUtf8(QUrl::toPercentEncoding(value)));
    if (!items.isEmpty())
        server.setQuery(items.join(u'&'), QUrl::StrictMode);
    QNetworkRequest request(server);
    // A redirect would let whatever answers here send the application elsewhere.
    request.setAttribute(QNetworkRequest::RedirectPolicyAttribute,
                         QNetworkRequest::ManualRedirectPolicy);
    // As sent: the limit counts the bytes held, which a compressed answer would not.
    request.setRawHeader("Accept-Encoding", "identity");
    return request;
}

void Server::bound(QNetworkReply *reply, qint64 most, std::chrono::milliseconds time)
{
    // Without it Qt takes in all that is sent while this thread is busy. Above the limit, so
    // that passing it is seen.
    reply->setReadBufferSize(2 * most);
    connect(reply, &QNetworkReply::readyRead, reply, [reply, most] {
        if (reply->bytesAvailable() > most) {
            reply->setProperty("tooBig", true);
            reply->abort();
        }
    });
    QTimer::singleShot(time, reply, [reply] {
        reply->setProperty("late", true);
        reply->abort();
    });
}

void Server::drop(QNetworkReply *&reply, const QObject *listener)
{
    if (!reply)
        return;
    reply->disconnect(listener);
    reply->abort();
    reply->deleteLater();
    reply = nullptr;
}

QString Server::failureOf(QNetworkReply &reply, QJsonObject &answer, const QString &unavailable)
{
    if (reply.property("tooBig").toBool())
        return tr("La réponse du serveur est trop grosse.");
    const int status = reply.attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
    if (status != 0 && reply.property("late").toBool())
        return tr("Le serveur n’a pas répondu à temps.");
    if (status == 403)
        return tr("Le serveur a refusé la demande : il répond à localhost ou à une "
                  "adresse IP, pas à un autre nom.");
    const QNetworkReply::NetworkError failure = reply.error();
    const QString cause = reply.errorString();
    answer = QJsonDocument::fromJson(reply.readAll()).object();
    if (status != 0 && status != 200) {
        // Cut: it goes on the screen.
        QString said = answer.value(u"error"_s).toString().left(300);
        if (!said.isEmpty() && said.back().isHighSurrogate())
            said.chop(1);
        if (said.isEmpty())
            return tr("Le serveur a répondu %1.").arg(status);
        // The server's sentence names the file: the media folder is not what is wrong.
        if (said.contains(u"flow.db"_s))
            return tr("La base de progression du serveur est illisible : mettez de "
                      "côté flow.db, dans son dossier de données, et redémarrez-le.");
        return status == 503 ? QString(unavailable).replace(u"%1"_s, said) : said;
    }
    // A machine that is off refuses, or lets the whole time pass. One that is there and has no
    // certificate to show is something else.
    if (status == 0 && failure != QNetworkReply::SslHandshakeFailedError)
        return unreachable();
    if (failure != QNetworkReply::NoError)
        return tr("Le serveur est injoignable : %1").arg(cause);
    return {};
}
