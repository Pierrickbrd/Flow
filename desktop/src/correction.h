#pragma once

#include "server.h"

#include <QNetworkAccessManager>

#include <chrono>

// Tells the server which work a video is. Apart from the pages, which drop a request for the next
// one: what is being written is never given up, but by the end of the application.
class Correction : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(bool sending READ sending NOTIFY sendingChanged)

public:
    explicit Correction(QObject *parent = nullptr,
                        std::chrono::milliseconds timeout = Server::longest);

    bool sending() const { return m_reply != nullptr; }

    // One at a time: nothing while another is on its way. Ends in corrected() or failed().
    Q_INVOKABLE void send(const QString &video, const QString &work);

signals:
    void sendingChanged();
    void corrected(const QString &work);
    // Why, in words for the screen.
    void failed(const QString &error);

private:
    void finish(const QString &work);

    QNetworkAccessManager m_network;
    std::chrono::milliseconds m_timeout;
    QUrl m_server = Server::address();
    QNetworkReply *m_reply = nullptr;
};
