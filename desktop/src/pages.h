#pragma once

#include "server.h"

#include <QNetworkAccessManager>
#include <QVariantMap>

#include <chrono>

// One page as the server answers it, for one screen. One request at a time: a new one drops the
// one before, whose answer is never heard of. Everything shown comes from the answer: nothing is
// sorted, filtered or counted here.
class ServerPage : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QVariantMap answer READ answer NOTIFY answerChanged)
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)
    Q_PROPERTY(bool loading READ loading NOTIFY loadingChanged)

public:
    explicit ServerPage(QObject *parent = nullptr,
                        std::chrono::milliseconds timeout = Server::longest);

    // As contract/openapi.yaml has it; empty until it comes. The same page asked again, be it
    // with other filters, keeps what it shows until the new answer, and through a failure, but
    // for a work that is no longer there.
    QVariantMap answer() const { return m_answer; }
    QString error() const { return m_error; }
    bool loading() const { return m_reply != nullptr; }

    // films, series, animes, or all.
    Q_INVOKABLE void home(const QString &category = {});
    Q_INVOKABLE void filters(const QString &category = {});
    // By q, category, genre, year, unseen and sort: an empty one is not asked, nor is another.
    Q_INVOKABLE void works(const QVariantMap &asked = {});
    Q_INVOKABLE void work(const QString &id);
    // On TMDB: movie or tv, and a title.
    Q_INVOKABLE void search(const QString &type, const QString &title);
    // Says which work a video is, none when empty: corrected() once it is kept. The answer shown,
    // that of a search, stays.
    Q_INVOKABLE void correct(const QString &video, const QString &work);
    // The last page asked, again.
    Q_INVOKABLE void reload();
    // Back to nothing asked and nothing shown.
    Q_INVOKABLE void clear();

signals:
    void answerChanged();
    void errorChanged();
    void loadingChanged();
    void corrected();

private:
    void ask(const QString &path, const Server::Query &query = {});
    void follow(QNetworkReply *reply, void (ServerPage::*then)());
    void read();
    void kept();
    void show(const QVariantMap &answer, const QString &error);

    QNetworkAccessManager m_network;
    std::chrono::milliseconds m_timeout;
    QUrl m_server;
    QNetworkReply *m_reply = nullptr;
    // The last page asked; without an address when there is none.
    QNetworkRequest m_asked;
    // What the answer is of: the path, and the category or the type.
    QString m_subject;
    QVariantMap m_answer;
    QString m_error;
};
