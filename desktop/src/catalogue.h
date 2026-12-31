#pragma once

#include <QNetworkAccessManager>
#include <QObject>
#include <QString>
#include <QStringList>
#include <QTimer>
#include <QUrl>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

#include <chrono>

class QNetworkReply;

// What the server has: its videos, asked over its API. It knows nothing of the player.
class Catalogue : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QUrl server READ server CONSTANT)
    Q_PROPERTY(QVariantList videos READ videos NOTIFY videosChanged)
    Q_PROPERTY(QStringList skipped READ skipped NOTIFY videosChanged)
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)
    Q_PROPERTY(bool loading READ loading NOTIFY loadingChanged)

public:
    // The server has 30 s to list the folder of a disk that is waking up: a little more here.
    explicit Catalogue(QObject *parent = nullptr,
                       std::chrono::milliseconds timeout = std::chrono::seconds(35));

    // FLOW_SERVER, or this machine's; empty when FLOW_SERVER is refused.
    QUrl server() const { return m_server; }
    // Each video with its id, its name and its folder.
    QVariantList videos() const { return m_videos; }
    // The folders the server could not read.
    QStringList skipped() const { return m_skipped; }
    QString error() const { return m_error; }
    bool loading() const { return m_reply != nullptr; }

    Q_INVOKABLE void reload();
    // Empty for what is not an identifier of the server's.
    Q_INVOKABLE QUrl fileUrl(const QString &id) const;

signals:
    void videosChanged();
    void errorChanged();
    void loadingChanged();

private:
    void read();
    void drop();
    void finish(const QVariantList &videos, const QStringList &skipped, const QString &error);

    QNetworkAccessManager m_network;
    // For the whole answer: a transfer timeout starts again at every byte.
    QTimer m_deadline;
    QUrl m_server;
    QNetworkReply *m_reply = nullptr;
    QVariantList m_videos;
    QStringList m_skipped;
    QString m_error;
};
