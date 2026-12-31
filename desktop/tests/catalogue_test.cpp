#include "catalogue.h"

#include <QNetworkProxy>
#include <QPointer>
#include <QSignalSpy>
#include <QTcpServer>
#include <QTcpSocket>
#include <QTest>
#include <QTimer>

#include <atomic>
#include <future>
#include <thread>

using namespace Qt::StringLiterals;
using namespace std::chrono_literals;

namespace {

QByteArray answer(const QByteArray &body, const QByteArray &status = "200 OK",
                  const QByteArray &headers = {})
{
    return "HTTP/1.1 " + status + "\r\nConnection: close\r\nContent-Length: "
        + QByteArray::number(body.size()) + "\r\n" + headers + "\r\n" + body;
}

QByteArray listing(const QByteArray &name)
{
    return answer(R"({"videos":[{"id":"0123456789abcdef","name":")" + name
                  + R"(","folder":"Films","size":1}],"skipped":[]})");
}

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

} // namespace

// A server made of a socket on this machine: nothing leaves it.
class CatalogueTest : public QObject
{
    Q_OBJECT

private:
    // What reload() ends on, against a server answering `reply`.
    static QString errorFor(const QByteArray &reply)
    {
        FakeServer server(reply);
        qputenv("FLOW_SERVER", server.address());
        Catalogue catalogue;
        catalogue.reload();
        [&] { QTRY_VERIFY(!catalogue.loading()); }();
        return catalogue.videos().isEmpty() ? catalogue.error() : u"videos were given"_s;
    }

private slots:
    void cleanup() { qunsetenv("FLOW_SERVER"); }

    void the_videos_the_server_lists_are_given()
    {
        FakeServer server(answer(
            R"({"videos":[{"id":"0123456789abcdef","name":"Amélie","folder":"","size":1},)"
            R"({"id":"fedcba9876543210","name":"千と千尋","folder":"Animés","size":2}],)"
            R"("skipped":["Perdu"]})"));
        qputenv("FLOW_SERVER", server.address());
        Catalogue catalogue;
        QSignalSpy videos(&catalogue, &Catalogue::videosChanged);
        QSignalSpy loading(&catalogue, &Catalogue::loadingChanged);

        catalogue.reload();
        QVERIFY(catalogue.loading());
        QTRY_VERIFY(!catalogue.loading());

        QCOMPARE(catalogue.error(), QString());
        const QVariantList expected = {
            QVariantMap{{u"id"_s, u"0123456789abcdef"_s}, {u"name"_s, u"Amélie"_s},
                        {u"folder"_s, u""_s}},
            QVariantMap{{u"id"_s, u"fedcba9876543210"_s}, {u"name"_s, u"千と千尋"_s},
                        {u"folder"_s, u"Animés"_s}}};
        QCOMPARE(catalogue.videos(), expected);
        QCOMPARE(catalogue.skipped(), QStringList{u"Perdu"_s});
        QCOMPARE(videos.size(), 1);
        QCOMPARE(loading.size(), 2);
        QVERIFY(server.requests.first().startsWith("GET /videos HTTP/1.1\r\n"));
        QVERIFY(server.requests.first().contains("\r\nAccept-Encoding: identity\r\n"));
    }

    void a_field_it_does_not_know_is_passed_over()
    {
        FakeServer server(answer(
            R"({"videos":[{"id":"0123456789abcdef","name":"a","folder":"","size":1,"new":[]}],)"
            R"("new":true})"));
        qputenv("FLOW_SERVER", server.address());
        Catalogue catalogue;
        catalogue.reload();
        QTRY_VERIFY(!catalogue.loading());
        QCOMPARE(catalogue.error(), QString());
        QCOMPARE(catalogue.videos().size(), 1);
    }

    void an_answer_that_is_not_json_is_said()
    {
        const QString unreadable = u"The server's answer cannot be read."_s;
        QCOMPARE(errorFor(answer("<html>")), unreadable);
        QCOMPARE(errorFor(answer("[]")), unreadable);
        QCOMPARE(errorFor(answer(R"({"videos":{}})")), unreadable);
    }

    void a_server_that_is_not_there_is_said()
    {
        QTcpServer closed;
        QVERIFY(closed.listen(QHostAddress::LocalHost));
        qputenv("FLOW_SERVER", "http://127.0.0.1:" + QByteArray::number(closed.serverPort()));
        closed.close();
        Catalogue catalogue;
        catalogue.reload();
        QTRY_VERIFY(!catalogue.loading());
        QVERIFY2(catalogue.error().startsWith(u"The server cannot be reached"_s),
                 qPrintable(catalogue.error()));
    }

    void an_answer_cut_short_is_said()
    {
        FakeServer server;
        qputenv("FLOW_SERVER", server.address());
        Catalogue catalogue;
        catalogue.reload();
        QTRY_COMPARE(server.requests.size(), 1);
        server.sockets[0]->write("HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{");
        server.sockets[0]->disconnectFromHost();
        QTRY_VERIFY(!catalogue.loading());
        QVERIFY2(catalogue.error().startsWith(u"The server cannot be reached"_s),
                 qPrintable(catalogue.error()));
    }

    void a_server_that_does_not_answer_is_said()
    {
        FakeServer server;
        qputenv("FLOW_SERVER", server.address());
        Catalogue catalogue(nullptr, 100ms);
        catalogue.reload();
        QTRY_VERIFY(!catalogue.loading());
        QCOMPARE(catalogue.error(), u"The server did not answer in time."_s);
    }

    void a_server_that_trickles_is_given_up()
    {
        FakeServer server;
        qputenv("FLOW_SERVER", server.address());
        Catalogue catalogue(nullptr, 1s);
        catalogue.reload();
        QTRY_COMPARE(server.requests.size(), 1);
        server.sockets[0]->write("HTTP/1.1 200 OK\r\nContent-Length: 100000\r\n\r\n");
        QTimer trickle;
        connect(&trickle, &QTimer::timeout, this, [&] {
            if (server.sockets[0])
                server.sockets[0]->write(" ");
        });
        trickle.start(20);
        QTRY_VERIFY_WITH_TIMEOUT(!catalogue.loading(), 10000);
        QCOMPARE(catalogue.error(), u"The server did not answer in time."_s);
    }

    void a_503_says_what_the_server_said()
    {
        for (const char *status : {"503 Service Unavailable", "500 Internal Server Error"}) {
            QCOMPARE(errorFor(answer(R"({"error":"the media folder cannot be read"})", status)),
                     u"the media folder cannot be read"_s);
        }
        QCOMPARE(errorFor(answer("oops", "502 Bad Gateway")), u"The server answered 502."_s);
        QCOMPARE(errorFor(answer(R"({"error":")" + QByteArray(1000, 'a') + R"("})",
                                 "503 Service Unavailable")),
                 QString(300, u'a'));
        // The cut does not leave half of a character: the 300th unit opens a pair.
        const QByteArray astride = "{\"error\":\"" + QByteArray(299, 'a') + "😀b\"}";
        QCOMPARE(errorFor(answer(astride, "503 Service Unavailable")), QString(299, u'a'));
    }

    void a_403_says_which_names_the_server_answers_to()
    {
        QCOMPARE(errorFor(answer(R"({"error":"this request is refused"})", "403 Forbidden")),
                 u"The server refused the request: it answers to localhost or an IP address, "
                 u"not to another name."_s);
    }

    void the_next_answer_clears_the_error()
    {
        FakeServer server(answer("", "500 Internal Server Error"));
        qputenv("FLOW_SERVER", server.address());
        Catalogue catalogue;
        catalogue.reload();
        QTRY_VERIFY(!catalogue.loading());
        QVERIFY(!catalogue.error().isEmpty());
        server.reply = listing("a");
        catalogue.reload();
        QCOMPARE(catalogue.error(), QString());
        QTRY_COMPARE(catalogue.videos().size(), 1);
    }

    void the_last_reload_asked_wins()
    {
        FakeServer server;
        qputenv("FLOW_SERVER", server.address());
        Catalogue catalogue;
        catalogue.reload();
        QTRY_COMPARE(server.requests.size(), 1);
        catalogue.reload();
        QTRY_COMPARE(server.requests.size(), 2);
        // The first is given up: its connection closes.
        QTRY_VERIFY(!server.sockets[0]
                    || server.sockets[0]->state() == QAbstractSocket::UnconnectedState);
        server.sockets[1]->write(listing("second"));
        QTRY_VERIFY(!catalogue.loading());
        QCOMPARE(catalogue.error(), QString());
        QCOMPARE(catalogue.videos().value(0).toMap().value(u"name"_s), u"second"_s);
    }

    void the_environments_proxy_is_not_used()
    {
        const QNetworkProxy before = QNetworkProxy::applicationProxy();
        QNetworkProxy::setApplicationProxy({QNetworkProxy::HttpProxy, u"127.0.0.1"_s, 1});
        FakeServer server(listing("a"));
        // Qt never takes a proxy to a loopback address: 0.0.0.0 reaches this machine too, and is
        // not one to Qt.
        qputenv("FLOW_SERVER", "http://0.0.0.0:" + QByteArray::number(server.serverPort()));
        Catalogue catalogue;
        catalogue.reload();
        const bool done = QTest::qWaitFor([&] { return !catalogue.loading(); });
        QNetworkProxy::setApplicationProxy(before);
        QVERIFY(done);
        QCOMPARE(catalogue.error(), QString());
        QCOMPARE(server.requests.size(), 1);
    }

    void a_redirect_is_not_followed()
    {
        FakeServer elsewhere(listing("stranger"));
        QCOMPARE(errorFor(answer("", "302 Found",
                                 "Location: " + elsewhere.address() + "/videos\r\n")),
                 u"The server answered 302."_s);
        QCOMPARE(elsewhere.requests.size(), 0);
    }

    void the_address_comes_from_the_environment()
    {
        QCOMPARE(Catalogue().server(), QUrl(u"http://127.0.0.1:8482"_s));
        qputenv("FLOW_SERVER", "");
        QCOMPARE(Catalogue().server(), QUrl(u"http://127.0.0.1:8482"_s));
        qputenv("FLOW_SERVER", "https://[::1]:9/");
        QCOMPARE(Catalogue().server(), QUrl(u"https://[::1]:9"_s));
        QCOMPARE(Catalogue().fileUrl(u"0123456789abcdef"_s),
                 QUrl(u"https://[::1]:9/videos/0123456789abcdef/file"_s));
    }

    void an_address_that_is_not_http_is_refused()
    {
        for (const char *address :
             {"file:///etc/passwd", "av://lavfi:testsrc", "ftp://127.0.0.1", "127.0.0.1:8482",
              "localhost", "http://", "http:///videos", "http://127.0.0.1:99999",
              "http://me:secret@127.0.0.1", "http://me@127.0.0.1", "http://127.0.0.1/flow",
              "http://127.0.0.1?a=1", "http://127.0.0.1#a"}) {
            qputenv("FLOW_SERVER", address);
            Catalogue catalogue;
            QVERIFY2(catalogue.server().isEmpty(), address);
            QCOMPARE(catalogue.error(),
                     u"FLOW_SERVER must be http:// or https://, a host and at most a port."_s);
            catalogue.reload();
            QVERIFY(!catalogue.loading());
            QVERIFY(!catalogue.error().isEmpty());
            QCOMPARE(catalogue.fileUrl(u"0123456789abcdef"_s), QUrl());
        }
    }

    void an_identifier_that_is_not_one_is_left_out()
    {
        const QStringList wrong = {u""_s, u"file:/etc/passwd"_s, u"av://x"_s, u"../../health"_s,
                                   u"0123456789ABCDEF"_s, u"0123456789abcde"_s,
                                   u"0123456789abcdef0"_s, u"0123456789abcdef\n"_s};
        for (const QString &id : wrong)
            QCOMPARE(Catalogue().fileUrl(id), QUrl());

        FakeServer server(answer(R"({"videos":[{"id":"av://x","name":"a","folder":""},)"
                                 R"({"name":"b"},1,)"
                                 R"({"id":"0123456789abcdef","name":"c","folder":""}]})"));
        qputenv("FLOW_SERVER", server.address());
        Catalogue catalogue;
        catalogue.reload();
        QTRY_VERIFY(!catalogue.loading());
        QCOMPARE(catalogue.videos().size(), 1);
        QCOMPARE(catalogue.videos().value(0).toMap().value(u"name"_s), u"c"_s);
    }

    void what_is_not_a_name_is_left_out()
    {
        FakeServer server(answer(R"({"videos":[{"id":"0123456789abcdef"},)"
                                 R"({"id":"0123456789abcdef","name":1},)"
                                 R"({"id":"0123456789abcdef","name":"c"}],)"
                                 R"("skipped":[1,null,"a",{}]})"));
        qputenv("FLOW_SERVER", server.address());
        Catalogue catalogue;
        catalogue.reload();
        QTRY_VERIFY(!catalogue.loading());
        QCOMPARE(catalogue.videos().size(), 1);
        QCOMPARE(catalogue.skipped(), QStringList{u"a"_s});
    }

    void a_catalogue_destroyed_while_asking_gives_up()
    {
        FakeServer server;
        qputenv("FLOW_SERVER", server.address());
        auto catalogue = std::make_unique<Catalogue>();
        catalogue->reload();
        QTRY_COMPARE(server.requests.size(), 1);
        catalogue.reset();
        QTRY_VERIFY(!server.sockets[0]
                    || server.sockets[0]->state() == QAbstractSocket::UnconnectedState);
    }

    // The server has its own thread: it goes on sending while this one, the interface's, is held.
    void an_answer_is_not_taken_in_while_nobody_reads_it()
    {
        constexpr int megabytes = 128;
        std::promise<quint16> port;
        std::atomic<bool> asked = false;
        int sent = 0;
        std::thread server([&] {
            QTcpServer listener;
            listener.listen(QHostAddress::LocalHost);
            port.set_value(listener.serverPort());
            if (!listener.waitForNewConnection(5000))
                return;
            QTcpSocket *socket = listener.nextPendingConnection();
            socket->waitForReadyRead(5000);
            asked = true;
            // Time for this thread's caller to stop reading.
            std::this_thread::sleep_for(100ms);
            socket->write("HTTP/1.1 200 OK\r\nContent-Length: "
                          + QByteArray::number(megabytes << 20) + "\r\n\r\n");
            const QByteArray megabyte(1 << 20, ' ');
            while (sent < megabytes) {
                socket->write(megabyte);
                while (socket->bytesToWrite() > 0 && socket->waitForBytesWritten(500)) { }
                if (socket->bytesToWrite() > 0)
                    break;
                ++sent;
            }
        });
        qputenv("FLOW_SERVER", "http://127.0.0.1:" + QByteArray::number(port.get_future().get()));
        Catalogue catalogue;
        catalogue.reload();
        const bool reached = QTest::qWaitFor([&] { return asked.load(); });
        server.join();
        QVERIFY(reached);
        // The limit, and what the system's own buffers hold.
        QVERIFY2(sent < 64, qPrintable(QString::number(sent)));
        QTRY_VERIFY(!catalogue.loading());
        QCOMPARE(catalogue.error(), u"The server's answer is too big."_s);
    }

    void an_answer_too_big_is_refused()
    {
        const QByteArray body = R"({"videos":[]})" + QByteArray(8 * 1024 * 1024, ' ');
        QCOMPARE(errorFor(answer(body)), u"The server's answer is too big."_s);
    }
};

QTEST_GUILESS_MAIN(CatalogueTest)
#include "catalogue_test.moc"
