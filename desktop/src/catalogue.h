#pragma once

#include "server.h"

#include <QHash>
#include <QNetworkAccessManager>
#include <QObject>
#include <QSet>
#include <QString>
#include <QStringList>
#include <QUrl>
#include <QVariantList>
#include <QVariantMap>
#include <QtQml/qqmlregistration.h>

#include <chrono>

class QNetworkReply;

// What the server has: its videos and where each was left, asked and told over its API. It knows
// nothing of the player.
class Catalogue : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QUrl server READ server CONSTANT)
    Q_PROPERTY(QVariantList videos READ videos NOTIFY videosChanged)
    Q_PROPERTY(QStringList skipped READ skipped NOTIFY videosChanged)
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)
    Q_PROPERTY(bool loading READ loading NOTIFY loadingChanged)
    Q_PROPERTY(QVariantMap progress READ progress NOTIFY progressChanged)
    Q_PROPERTY(bool sending READ sending NOTIFY sendingChanged)

public:
    explicit Catalogue(QObject *parent = nullptr,
                       std::chrono::milliseconds timeout = Server::longest);

    // FLOW_SERVER, or this machine's; empty when FLOW_SERVER is refused.
    QUrl server() const { return m_server; }
    // Each video with its id, its name as the player shows it, and that of its file.
    QVariantList videos() const { return m_videos; }
    // The folders the server could not read, or that held videos and are now empty.
    QStringList skipped() const { return m_skipped; }
    // Why the list could not be read, until it is.
    QString error() const { return m_error; }
    bool loading() const { return m_reply != nullptr; }
    // By identifier, the position and the duration of the videos that can be taken up again.
    QVariantMap progress() const { return m_progress; }
    // Whether a position is still on its way.
    bool sending() const { return m_put != nullptr; }

    // Where the end credits of a video start, in seconds; 0 when the server says nothing.
    Q_INVOKABLE double seenFrom(const QString &id) const { return m_seenFrom.value(id); }
    // Whether `progress` speaks for this video: the list was read once, or it was kept here.
    Q_INVOKABLE bool knows(const QString &id) const { return m_listed || m_kept.contains(id); }
    Q_INVOKABLE void reload();
    // The list again once every position has left, without a word: a failure keeps what is there.
    // While a position cannot be sent, the list is not asked for, unless the server answered 503:
    // that video may be away for long.
    Q_INVOKABLE void refresh();
    // Sends what waits, a position the server could not take included.
    Q_INVOKABLE void send();
    // Tells the server where a video was left, in seconds. One request at a time: meanwhile the
    // last position of each video waits, so that none arrives before an older one.
    Q_INVOKABLE void keep(const QString &id, double position, double duration);
    // Empty for what is not an identifier of the server's.
    Q_INVOKABLE QUrl fileUrl(const QString &id) const;

signals:
    void videosChanged();
    void errorChanged();
    void loadingChanged();
    void progressChanged();
    void sendingChanged();

private:
    // A position to be told, and when it was read, in milliseconds since the machine started,
    // the time it slept included (CLOCK_BOOTTIME).
    struct Told {
        double position;
        double duration;
        qint64 read;
    };

    void ask();
    void next();
    void sent(const QString &id, const Told &told);
    void read();
    void finish(const QVariantList &videos, const QStringList &skipped, const QString &error);

    QNetworkAccessManager m_network;
    // For each request, its whole answer included.
    std::chrono::milliseconds m_timeout;
    QUrl m_server = Server::address();
    QNetworkReply *m_reply = nullptr;
    QNetworkReply *m_put = nullptr;
    // By identifier, what to send next.
    QHash<QString, Told> m_waiting;
    // Answered 503: sent again by refresh() or send(), not with the next position kept.
    QHash<QString, Told> m_refused;
    // A list is wanted once the positions have left; and the one asked for is that one.
    bool m_stale = false;
    bool m_quiet = false;
    // When a position last could not be taken, as `read` counts: one read until then was held
    // back, and only such a one says its age.
    qint64 m_failed = 0;
    // The position that failed last has had its second chance.
    bool m_resent = false;
    QVariantMap m_progress;
    bool m_listed = false;
    QSet<QString> m_kept;
    QHash<QString, double> m_seenFrom;
    QVariantList m_videos;
    QStringList m_skipped;
    QString m_error;
};
