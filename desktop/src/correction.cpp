#include "correction.h"

#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkProxy>

using namespace Qt::StringLiterals;

namespace {

// Why it was not kept, empty when it was. The server's own sentences are in English: each status
// has one of ours.
QString failureOf(QNetworkReply &reply)
{
    const int status = reply.attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
    if (status == 204 && reply.error() == QNetworkReply::NoError)
        return {};
    switch (status) {
    case 400:
        return Correction::tr("Ce titre ne convient pas à ce fichier.");
    case 404:
        return Correction::tr("Ce fichier n’est plus dans la bibliothèque.");
    case 409:
        return Correction::tr("Le nom de ce fichier n’est pas reconnu : il faut d’abord le "
                              "renommer.");
    // No answer, one that is refused, or a database that cannot be written: as for a page.
    case 0:
    case 403:
    case 503: {
        QJsonObject answer;
        return Server::failureOf(reply, answer,
                                 Correction::tr("La correction n’a pas été gardée : le serveur "
                                                "ne peut pas l’écrire pour l’instant."));
    }
    default:
        return Correction::tr("La correction n’a pas été gardée : le serveur a répondu %1.")
            .arg(status);
    }
}

} // namespace

Correction::Correction(QObject *parent, std::chrono::milliseconds timeout)
    : QObject(parent), m_timeout(timeout), m_server(Server::address())
{
    // The server is on this network: a proxy would only see what is asked of it.
    m_network.setProxy(QNetworkProxy::NoProxy);
}

void Correction::send(const QString &video, const QString &work)
{
    if (m_reply)
        return;
    if (m_server.isEmpty())
        return emit failed(Server::badAddress());
    if (!Server::isIdentifier(video) || !Server::isWork(work))
        return emit failed(tr("Ce titre ne convient pas à ce fichier."));
    QNetworkRequest request = Server::request(m_server, u"/videos/%1/work"_s.arg(video));
    request.setHeader(QNetworkRequest::ContentTypeHeader, u"application/json"_s);
    m_reply = m_network.put(request, QJsonDocument(QJsonObject{{u"work"_s, work}}).toJson());
    Server::bound(m_reply, Server::maxAnswer, m_timeout);
    connect(m_reply, &QNetworkReply::finished, this, [this, work] { finish(work); });
    emit sendingChanged();
}

void Correction::finish(const QString &work)
{
    const QString error = failureOf(*m_reply);
    Server::drop(m_reply, this);
    emit sendingChanged();
    if (error.isEmpty())
        emit corrected(work);
    else
        emit failed(error);
}
