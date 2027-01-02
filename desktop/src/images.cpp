#include "images.h"

#include <QNetworkAccessManager>
#include <QNetworkProxy>

namespace {

class ImageAccess : public QNetworkAccessManager
{
public:
    ImageAccess(QObject *parent, std::chrono::milliseconds timeout)
        : QNetworkAccessManager(parent), m_timeout(timeout)
    {
        // The server is on this network: a proxy would only see what is asked of it.
        setProxy(QNetworkProxy::NoProxy);
    }

protected:
    QNetworkReply *createRequest(Operation operation, const QNetworkRequest &asked,
                                 QIODevice *) override
    {
        // The engine follows redirects by itself: wherever they lead comes through here too.
        const QUrl url = asked.url();
        const QUrl image = Server::image(url.fileName());
        const bool given = operation == GetOperation && !image.isEmpty() && url == image;
        // Qt answers a request without an address by an error, which is what a refusal is.
        QNetworkReply *reply = QNetworkAccessManager::createRequest(
            GetOperation, given ? Server::request(image, image.path()) : QNetworkRequest());
        Server::bound(reply, Server::maxAnswer, m_timeout);
        return reply;
    }

private:
    std::chrono::milliseconds m_timeout;
};

} // namespace

QNetworkAccessManager *ImageAccessFactory::create(QObject *parent)
{
    return new ImageAccess(parent, m_timeout); // NOSONAR: Qt takes it
}
