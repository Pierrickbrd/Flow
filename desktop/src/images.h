#pragma once

#include "server.h"

#include <QQmlNetworkAccessManagerFactory>

#include <chrono>

// What the QML engine reaches the network with: the images of the server, within the bounds of
// any other request, and nothing else. None is kept on this side: one that was not there yet is
// asked for again. It has to outlive the engine, which does not own it.
class ImageAccessFactory : public QQmlNetworkAccessManagerFactory
{
public:
    explicit ImageAccessFactory(std::chrono::milliseconds timeout = Server::longest)
        : m_timeout(timeout)
    {
    }

    // Called from the threads that load images too.
    QNetworkAccessManager *create(QObject *parent) override;

private:
    std::chrono::milliseconds m_timeout;
};
