#pragma once

#include <QNetworkReply>
#include <QNetworkRequest>
#include <QObject>
#include <QUrl>
#include <QtQml/qqmlregistration.h>

#include <chrono>
#include <utility>

class QJsonObject;

// How the server is reached: where it is, what may be asked of it, within which bounds, and what
// its failures are called. Of this, QML only sees image() and unreachable().
class Server : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

public:
    // The server has 30 s to list the folder of a disk that is waking up, then 30 s for its
    // database: a little more than both here.
    static constexpr std::chrono::milliseconds longest = std::chrono::seconds(65);
    static constexpr qint64 maxAnswer = 8 * 1024 * 1024;

    using Query = QList<std::pair<QString, QString>>;

    // FLOW_SERVER, or this machine's; empty when FLOW_SERVER is refused, as badAddress() says.
    static QUrl address();
    static QString badAddress();
    // The failure of a server that says nothing at all, which a page draws in its own way.
    Q_INVOKABLE static QString unreachable();

    // Of a video.
    static bool isIdentifier(const QString &id);
    // Of a film or of a series: movie-N or tv-N.
    static bool isWork(const QString &id);
    // Where an image of this name is, to give to an Image; empty for what is not the name of one.
    Q_INVOKABLE static QUrl image(const QString &name);

    static QNetworkRequest request(QUrl server, const QString &path, const Query &query = {});
    // Gives a request up past `most` bytes, or past its time: for the whole answer, as a transfer
    // timeout starts again at every byte. Says which in the reply, before it finishes.
    static void bound(QNetworkReply *reply, qint64 most, std::chrono::milliseconds time);
    // Gives up the request under way, if any: `listener` hears nothing more of it.
    static void drop(QNetworkReply *&reply, const QObject *listener);
    // Why the answer did not come, in words for the screen; empty when it did, and then `answer`
    // is what it said. `unavailable` is the sentence of a 503, where %1,
    // if any, is the server's own.
    static QString failureOf(QNetworkReply &reply, QJsonObject &answer,
                             const QString &unavailable);
};
