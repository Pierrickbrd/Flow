#pragma once

#include <QHash>
#include <QPointer>
#include <QTcpServer>
#include <QTcpSocket>
#include <QUrl>

#include <algorithm>
#include <limits>

// For what a loaded machine may take its time over; nothing waits that long when all is well.
inline constexpr int patience = 60000;

// A whole answer, after which the connection is closed.
inline QByteArray httpResponse(const QByteArray &body, const QByteArray &status = "200 OK",
                               const QByteArray &headers = {})
{
    return "HTTP/1.1 " + status + "\r\nConnection: close\r\nContent-Length: "
        + QByteArray::number(body.size()) + "\r\n" + headers + "\r\n" + body;
}

// Serves files by ranges, as the Flow server does, and keeps the first line of each request.
class FileServer : public QTcpServer
{
public:
    explicit FileServer(const QByteArray &file) : m_file(file)
    {
        listen(QHostAddress::LocalHost);
        connect(this, &QTcpServer::newConnection, this, [this] {
            QTcpSocket *socket = nextPendingConnection();
            connect(socket, &QTcpSocket::readyRead, this, [this, socket] { answer(socket); });
        });
    }

    QUrl url(const QString &path = QStringLiteral("/film")) const
    {
        return QStringLiteral("http://127.0.0.1:%1%2").arg(serverPort()).arg(path);
    }

    // By path, what is served there in place of the file.
    QHash<QByteArray, QByteArray> others;
    // Nothing from there on is ever sent: the connection drops instead.
    qsizetype cut = std::numeric_limits<qsizetype>::max();
    // Nothing from there on is sent either, but the connection stays open.
    qsizetype stall = std::numeric_limits<qsizetype>::max();
    // Sent in place of any file when it is not empty.
    QByteArray refusal;
    // Takes the requests and never answers.
    bool silent = false;
    // So many of the next positions are hung up on, without an answer.
    int hangUps = 0;
    QList<QByteArray> requests;
    // What came with each, and the connections left unanswered.
    QList<QByteArray> bodies;
    QList<QPointer<QTcpSocket>> held;

private:
    void answer(QTcpSocket *socket)
    {
        QByteArray request = socket->property("request").toByteArray() + socket->readAll();
        socket->setProperty("request", request);
        const qsizetype head = request.indexOf("\r\n\r\n");
        const QByteArray sized = "\r\nContent-Length: ";
        const qsizetype size = request.indexOf(sized);
        const qsizetype length = size < 0
            ? 0
            : request.mid(size + sized.size(), request.indexOf('\r', size + 2) - size - sized.size())
                  .toLongLong();
        if (head < 0 || request.size() < head + 4 + length)
            return;
        requests.append(request.left(request.indexOf('\r')));
        bodies.append(request.mid(head + 4));
        // The connection may carry another request.
        socket->setProperty("request", QByteArray());
        if (silent) {
            held.append(socket);
            return;
        }
        if (request.startsWith("PUT ") && hangUps > 0) {
            --hangUps;
            socket->disconnectFromHost();
            return;
        }
        if (request.startsWith("PUT ")) {
            socket->write(httpResponse({}, "204 No Content"));
            socket->disconnectFromHost();
            return;
        }
        const QByteArray file = others.value(requests.last().split(' ').value(1), m_file);
        const QByteArray range = "\r\nRange: bytes=";
        const bool partial = request.contains(range);
        const qsizetype at = request.indexOf(range) + range.size();
        const qsizetype from =
            partial ? request.mid(at, request.indexOf('-', at) - at).toLongLong() : 0;
        if (!refusal.isEmpty()) {
            socket->write(refusal);
        } else if (from < cut) {
            socket->write((partial ? "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes "
                                         + QByteArray::number(from) + '-'
                                         + QByteArray::number(file.size() - 1) + '/'
                                         + QByteArray::number(file.size())
                                   : QByteArray("HTTP/1.1 200 OK"))
                          + "\r\nAccept-Ranges: bytes\r\nConnection: close\r\nContent-Length: "
                          + QByteArray::number(file.size() - from) + "\r\n\r\n");
            // A negative length would be the whole rest.
            socket->write(file.mid(from, std::max(qsizetype(0), std::min(cut, stall) - from)));
            if (stall < file.size())
                return;
        }
        socket->disconnectFromHost();
    }

    QByteArray m_file;
};

// Answers every request with `reply`, or keeps it for the test to answer when that is empty.
class FakeServer : public QTcpServer
{
public:
    explicit FakeServer(const QByteArray &reply = {}) : reply(reply)
    {
        listen(QHostAddress::LocalHost);
        connect(this, &QTcpServer::newConnection, this, [this] {
            QTcpSocket *socket = nextPendingConnection();
            connect(socket, &QTcpSocket::readyRead, this, [this, socket] {
                const QByteArray request = socket->readAll();
                requests.append(request);
                sockets.append(socket);
                if (!this->reply.isEmpty())
                    socket->write(this->reply);
            });
        });
    }

    QByteArray address() const { return "http://127.0.0.1:" + QByteArray::number(serverPort()); }

    QByteArray reply;
    QList<QByteArray> requests;
    QList<QPointer<QTcpSocket>> sockets;
};
