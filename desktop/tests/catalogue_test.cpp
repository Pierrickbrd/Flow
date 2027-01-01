#include "catalogue.h"
#include "fileserver.h"

#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkAccessManager>
#include <QNetworkProxy>
#include <QNetworkReply>
#include <QPointer>
#include <QRegularExpression>
#include <QSignalSpy>
#include <QTcpServer>
#include <QTcpSocket>
#include <QTest>
#include <QTimer>

#include <atomic>
#include <future>
#include <memory>
#include <thread>

using namespace Qt::StringLiterals;
using namespace std::chrono_literals;

namespace {

QByteArray listing(const QByteArray &name)
{
    return httpResponse(R"({"videos":[{"id":"0123456789abcdef","name":")" + name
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

// Without the age, which a slow machine adds to what waited a second.
QByteArray unaged(QByteArray body)
{
    static const QRegularExpression age(u"\"age\":\\d+,"_s);
    return QString::fromUtf8(body).remove(age).toUtf8();
}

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

    // The names listed for videos of these fields.
    static QStringList shownFor(const QStringList &videos)
    {
        QStringList entries;
        for (const QString &fields : videos) {
            const QString id = QString::number(entries.size()).rightJustified(16, u'0');
            entries.append(u"{\"id\":\"%1\",%2}"_s.arg(id, fields));
        }
        FakeServer server(httpResponse(
            (u"{\"videos\":["_s + entries.join(u',') + u"]}"_s).toUtf8()));
        qputenv("FLOW_SERVER", server.address());
        Catalogue catalogue;
        catalogue.reload();
        [&] { QTRY_VERIFY(!catalogue.loading()); }();
        QStringList names;
        for (const QVariant &video : catalogue.videos())
            names.append(video.toMap().value(u"name"_s).toString());
        return names;
    }

private slots:
    void cleanup() { qunsetenv("FLOW_SERVER"); }

    void the_videos_the_server_lists_are_given()
    {
        FakeServer server(httpResponse(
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

    void what_was_recognised_is_shown_in_the_order_of_titles_seasons_and_episodes()
    {
        const QLocale before;
        QLocale::setDefault(QLocale(QLocale::French, QLocale::France));
        const QStringList videos = {
            uR"("name":"a","kind":"episode","series":"Zèbre","season":2,"episode":1)"_s,
            uR"("name":"b","kind":"episode","series":"Zèbre","season":1,"episode":10)"_s,
            uR"("name":"c","kind":"episode","series":"zèbre","season":1,"episode":2,"title":"%1")"_s,
            uR"("name":"d","kind":"episode","series":"Zèbre","season":1,"episode":1,"lastEpisode":2)"_s,
            uR"("name":"e","kind":"episode","series":"Zèbre","season":0,"episode":3,"title":"Noël")"_s,
            uR"("name":"f","kind":"episode","series":"Zèbre","season":0,"episode":4,"lastEpisode":5)"_s,
            uR"("name":"g","kind":"film","title":"Étoile","year":1999)"_s,
            uR"("name":"h","kind":"film","title":"alpha %2","year":2000)"_s,
            uR"("name":"Film 10")"_s,
            uR"("name":"Film 2")"_s,
            uR"("name":"Zoo","kind":"film","title":"Zoo","year":2001)"_s,
            uR"("name":"Zoo","kind":"film","title":"Zoo","year":1990)"_s};
        const QStringList shown = shownFor(videos);
        QLocale::setDefault(before);
        QCOMPARE(shown, QStringList({u"alpha %2 (2000)"_s, u"Étoile (1999)"_s, u"Film 2"_s,
                                     u"Film 10"_s, u"Zèbre · Hors série 3 · Noël"_s,
                                     u"Zèbre · Hors série 4-5"_s, u"Zèbre · S1 E1-E2"_s,
                                     u"zèbre · S1 E2 · %1"_s, u"Zèbre · S1 E10"_s,
                                     u"Zèbre · S2 E1"_s, u"Zoo (1990)"_s, u"Zoo (2001)"_s}));
    }

    void titles_that_differ_by_their_accents_are_one_in_the_order()
    {
        const QStringList videos = {
            uR"("name":"a","kind":"episode","series":"Lumérin","season":1,"episode":1)"_s,
            uR"("name":"b","kind":"episode","series":"Lumerin","season":1,"episode":2)"_s,
            uR"("name":"c","kind":"episode","series":"Lumérin","season":1,"episode":3)"_s};
        QCOMPARE(shownFor(videos), QStringList({u"Lumérin · S1 E1"_s, u"Lumerin · S1 E2"_s,
                                                u"Lumérin · S1 E3"_s}));
    }

    void a_field_of_the_wrong_type_leaves_the_file_name()
    {
        const QStringList videos = {
            uR"("name":"1","kind":7,"title":"T","year":2000)"_s,
            uR"("name":"2","kind":"clip","title":"T","year":2000)"_s,
            uR"("name":"3","kind":"film","title":3,"year":2000)"_s,
            uR"("name":"4","kind":"film","title":"T","year":"2000")"_s,
            uR"("name":"5","kind":"episode","series":[],"season":1,"episode":1)"_s,
            uR"("name":"6","kind":"episode","series":"S","season":"1","episode":1)"_s,
            uR"("name":"7","kind":"episode","series":"S","season":1,"episode":1.5)"_s,
            uR"("name":"8","kind":"episode","series":"S","season":1,"episode":1,"title":4,"lastEpisode":"2")"_s};
        QCOMPARE(shownFor(videos), QStringList({u"1"_s, u"2"_s, u"3"_s, u"4"_s, u"5"_s, u"6"_s,
                                                u"7"_s, u"S · S1 E1"_s}));
    }

    void a_field_it_does_not_know_is_passed_over()
    {
        FakeServer server(httpResponse(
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
        const QString unreadable = u"La réponse du serveur est illisible."_s;
        QCOMPARE(errorFor(httpResponse("<html>")), unreadable);
        QCOMPARE(errorFor(httpResponse("[]")), unreadable);
        QCOMPARE(errorFor(httpResponse(R"({"videos":{}})")), unreadable);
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
        QVERIFY2(catalogue.error().startsWith(u"Le serveur est injoignable"_s),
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
        QVERIFY2(catalogue.error().startsWith(u"Le serveur est injoignable"_s),
                 qPrintable(catalogue.error()));
    }

    void a_server_that_does_not_answer_is_said()
    {
        FakeServer server;
        qputenv("FLOW_SERVER", server.address());
        Catalogue catalogue(nullptr, 100ms);
        catalogue.reload();
        QTRY_VERIFY(!catalogue.loading());
        QCOMPARE(catalogue.error(), u"Le serveur n’a pas répondu à temps."_s);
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
        QCOMPARE(catalogue.error(), u"Le serveur n’a pas répondu à temps."_s);
    }

    void a_503_says_what_the_server_said()
    {
        const QByteArray why = R"({"error":"the media folder cannot be read"})";
        QCOMPARE(errorFor(httpResponse(why, "503 Service Unavailable")),
                 u"Le serveur ne peut pas lire ses vidéos : the media folder cannot be read"_s);
        QCOMPARE(errorFor(httpResponse(why, "500 Internal Server Error")),
                 u"the media folder cannot be read"_s);
        QCOMPARE(errorFor(httpResponse("oops", "502 Bad Gateway")), u"Le serveur a répondu 502."_s);
        QCOMPARE(errorFor(httpResponse(R"({"error":")" + QByteArray(1000, 'a') + R"("})",
                                 "500 Internal Server Error")),
                 QString(300, u'a'));
        // The cut does not leave half of a character: the 300th unit opens a pair.
        const QByteArray astride = "{\"error\":\"" + QByteArray(299, 'a') + "😀b\"}";
        QCOMPARE(errorFor(httpResponse(astride, "500 Internal Server Error")), QString(299, u'a'));
    }

    void a_403_says_which_names_the_server_answers_to()
    {
        QCOMPARE(errorFor(httpResponse(R"({"error":"this request is refused"})", "403 Forbidden")),
                 u"Le serveur a refusé la demande : il répond à localhost ou à une adresse IP, "
                 u"pas à un autre nom."_s);
    }

    void the_next_answer_clears_the_error()
    {
        FakeServer server(httpResponse("", "500 Internal Server Error"));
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
        QCOMPARE(errorFor(httpResponse("", "302 Found",
                                 "Location: " + elsewhere.address() + "/videos\r\n")),
                 u"Le serveur a répondu 302."_s);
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
                     u"FLOW_SERVER doit être http:// ou https://, un hôte et au plus un port."_s);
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

        FakeServer server(httpResponse(R"({"videos":[{"id":"av://x","name":"a","folder":""},)"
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
        FakeServer server(httpResponse(R"({"videos":[{"id":"0123456789abcdef"},)"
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
        QCOMPARE(catalogue.error(), u"La réponse du serveur est trop grosse."_s);
    }

    void the_list_says_where_a_video_was_left()
    {
        FakeServer server(httpResponse(
            R"({"videos":[)"
            R"({"id":"0000000000000001","name":"a","progress":{"position":40,"duration":100}},)"
            R"({"id":"0000000000000002","name":"a","progress":{"position":100,"duration":100}},)"
            R"({"id":"0000000000000003","name":"a","progress":{"position":"40","duration":100}},)"
            R"({"id":"0000000000000004","name":"a","progress":1}]})"));
        qputenv("FLOW_SERVER", server.address());
        Catalogue catalogue;
        catalogue.reload();
        QTRY_VERIFY(!catalogue.loading());
        QCOMPARE(catalogue.videos().size(), 4);
        QCOMPARE(catalogue.progress(),
                 (QVariantMap{{u"0000000000000001"_s,
                               QVariantMap{{u"position"_s, 40.0}, {u"duration"_s, 100.0}}}}));
    }

    void what_is_no_position_is_not_sent()
    {
        FileServer server({});
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        const QString id = u"0123456789abcdef"_s;
        catalogue.keep(id, 0, 100);
        catalogue.keep(id, 29.9, 100);
        catalogue.keep(id, 40, 20);
        catalogue.keep(id, -1, 100);
        catalogue.keep(id, qQNaN(), 100);
        catalogue.keep(id, 40, 0);
        catalogue.keep(id, 40, qInf());
        catalogue.keep(u"../health"_s, 40, 100);
        QVERIFY(!catalogue.sending());

        qputenv("FLOW_SERVER", "ftp://127.0.0.1");
        Catalogue refused;
        refused.keep(id, 40, 100);
        refused.refresh();
        QVERIFY(!refused.sending());
        QVERIFY(!refused.loading());
    }

    void a_position_past_the_end_is_the_end()
    {
        FileServer server({});
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        catalogue.keep(u"0123456789abcdef"_s, 100.5, 100);
        QTRY_VERIFY(!catalogue.sending());
        QCOMPARE(server.requests,
                 QList<QByteArray>{"PUT /videos/0123456789abcdef/progress HTTP/1.1"});
        QCOMPARE(server.bodies, QList<QByteArray>{R"({"duration":100,"position":100})"});
    }

    void positions_leave_in_order_to_a_slow_server()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        QSignalSpy sending(&catalogue, &Catalogue::sendingChanged);
        const QString first = u"0000000000000001"_s;
        const QString second = u"0000000000000002"_s;
        catalogue.keep(first, 40, 100);
        QTRY_COMPARE(server.held.size(), 1);
        catalogue.keep(first, 50, 100);
        catalogue.keep(second, 60, 100);
        catalogue.keep(first, 55, 100);
        catalogue.refresh();
        QVERIFY(catalogue.sending());
        QVERIFY(!catalogue.loading());

        for (int i = 0; i < 3; ++i) {
            QTRY_COMPARE(server.held.size(), i + 1);
            server.held[i]->write(httpResponse({}, "204 No Content"));
        }
        // The list, only once all of them have left.
        QTRY_COMPARE(server.requests.size(), 4);
        QCOMPARE(server.requests.last(), "GET /videos HTTP/1.1");
        QVERIFY(!catalogue.sending());
        QCOMPARE(sending.size(), 2);
        QCOMPARE(server.bodies.first(), R"({"duration":100,"position":40})");
        QList<QByteArray> waited;
        for (int i = 1; i < 3; ++i)
            waited.append(server.requests[i].mid(12, 16) + unaged(server.bodies[i]));
        std::sort(waited.begin(), waited.end());
        QCOMPARE(waited,
                 (QList<QByteArray>{R"(0000000000000001{"duration":100,"position":55})",
                                    R"(0000000000000002{"duration":100,"position":60})"}));
    }

    void a_position_never_answered_does_not_hold_the_next()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue(nullptr, 1s);
        catalogue.keep(u"0000000000000001"_s, 40, 100);
        QTRY_VERIFY_WITH_TIMEOUT(!catalogue.sending(), patience);
        server.silent = false;
        // It left once and waits; the next order sends it with what came after.
        catalogue.keep(u"0000000000000002"_s, 50, 100);
        QTRY_COMPARE(server.requests.size(), 3);
        QTRY_VERIFY(!catalogue.sending());
    }

    void a_position_the_server_could_not_take_waits_for_the_next_order()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        catalogue.keep(u"0000000000000001"_s, 40, 100);
        catalogue.refresh();
        QTRY_COMPARE(server.held.size(), 1);
        server.held[0]->write(httpResponse({}, "500 Internal Server Error"));
        // Nothing is tried in a loop, and no list is read over what was not kept.
        QTRY_VERIFY(!catalogue.sending());
        QVERIFY(!catalogue.loading());

        server.silent = false;
        catalogue.refresh();
        QTRY_COMPARE(server.requests.size(), 3);
        QCOMPARE(server.requests[1], "PUT /videos/0000000000000001/progress HTTP/1.1");
        QCOMPARE(unaged(server.bodies[1]), R"({"duration":100,"position":40})");
        QCOMPARE(server.requests[2], "GET /videos HTTP/1.1");
    }

    void a_position_answered_503_holds_back_neither_the_others_nor_the_list()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        const QString first = u"0000000000000001"_s;
        catalogue.keep(first, 40, 100);
        catalogue.keep(u"0000000000000002"_s, 50, 100);
        catalogue.refresh();
        // Its folder is empty, or its disk away: that may last.
        const QByteArray away = httpResponse({}, "503 Service Unavailable");
        QTRY_COMPARE(server.held.size(), 1);
        server.held[0]->write(away);
        QTRY_COMPARE(server.held.size(), 2);
        QCOMPARE(server.requests[1], "PUT /videos/0000000000000002/progress HTTP/1.1");
        server.held[1]->write(httpResponse({}, "204 No Content"));
        QTRY_COMPARE(server.held.size(), 3);
        QCOMPARE(server.requests[2], "GET /videos HTTP/1.1");
        // What the server has is older than what it could not take.
        server.held[2]->write(httpResponse(
            R"({"videos":[{"id":"0000000000000001","name":"a",)"
            R"("progress":{"position":30,"duration":100}}]})"));
        QTRY_COMPARE(catalogue.videos().size(), 1);
        QCOMPARE(catalogue.progress()[first].toMap()[u"position"_s], 40.0);
        QVERIFY(!catalogue.sending());

        // Kept for the next order, and again after it.
        for (int i = 3; i < 7; i += 2) {
            catalogue.refresh();
            QTRY_COMPARE(server.held.size(), i + 1);
            QCOMPARE(server.requests[i], "PUT /videos/0000000000000001/progress HTTP/1.1");
            server.held[i]->write(away);
            QTRY_COMPARE(server.held.size(), i + 2);
            QCOMPARE(server.requests[i + 1], "GET /videos HTTP/1.1");
        }
    }

    void a_position_answered_503_does_not_leave_with_the_next_one_kept()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        catalogue.keep(u"0000000000000001"_s, 40, 100);
        QTRY_COMPARE(server.held.size(), 1);
        server.held[0]->write(httpResponse({}, "503 Service Unavailable"));
        QTRY_VERIFY(!catalogue.sending());

        // As the player tells it every few seconds.
        server.silent = false;
        for (int position : {50, 60}) {
            catalogue.keep(u"0000000000000002"_s, position, 100);
            QTRY_VERIFY(!catalogue.sending());
        }
        QCOMPARE(server.requests.size(), 3);
        QCOMPARE(server.requests[1], "PUT /videos/0000000000000002/progress HTTP/1.1");
        QCOMPARE(server.requests[2], "PUT /videos/0000000000000002/progress HTTP/1.1");

        catalogue.send();
        QTRY_COMPARE(server.requests.size(), 4);
        QCOMPARE(server.requests[3], "PUT /videos/0000000000000001/progress HTTP/1.1");
    }

    void a_newer_position_replaces_one_answered_503()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        const QString id = u"0000000000000001"_s;
        const QByteArray away = httpResponse({}, "503 Service Unavailable");
        catalogue.keep(id, 40, 100);
        QTRY_COMPARE(server.held.size(), 1);
        // While the other is on its way: it leaves next, and is the one kept.
        catalogue.keep(id, 50, 100);
        server.held[0]->write(away);
        QTRY_COMPARE(server.held.size(), 2);
        QCOMPARE(unaged(server.bodies[1]), R"({"duration":100,"position":50})");
        server.held[1]->write(away);
        QTRY_VERIFY(!catalogue.sending());

        server.silent = false;
        catalogue.keep(id, 60, 100);
        QTRY_VERIFY(!catalogue.sending());
        QCOMPARE(server.bodies.size(), 3);
        QCOMPARE(unaged(server.bodies[2]), R"({"duration":100,"position":60})");
        catalogue.send();
        QVERIFY(!catalogue.sending());
    }

    void a_position_that_waited_says_how_long()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        catalogue.keep(u"0000000000000001"_s, 40, 100);
        // Never sent yet, and held back by the failure of the one before.
        catalogue.keep(u"0000000000000002"_s, 50, 100);
        QTRY_COMPARE(server.held.size(), 1);
        // Said of nothing that leaves at once.
        QVERIFY(!server.bodies[0].contains("age"));
        server.held[0]->write(httpResponse({}, "500 Internal Server Error"));
        QTRY_VERIFY(!catalogue.sending());
        QTest::qWait(1100);
        server.silent = false;
        catalogue.send();
        QTRY_COMPARE(server.bodies.size(), 3);
        for (int i = 1; i < 3; ++i)
            QVERIFY(QJsonDocument::fromJson(server.bodies[i]).object()[u"age"_s].toInt() >= 1);
    }

    void a_position_that_only_waited_its_turn_says_no_age()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        catalogue.keep(u"0000000000000001"_s, 40, 100);
        catalogue.keep(u"0000000000000002"_s, 50, 100);
        QTRY_COMPARE(server.held.size(), 1);
        QTest::qWait(1100);
        server.held[0]->write(httpResponse({}, "204 No Content"));
        QTRY_COMPARE(server.bodies.size(), 2);
        QCOMPARE(server.bodies[1], R"({"duration":100,"position":50})");
    }

    void a_newer_position_takes_the_place_of_one_not_taken()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        catalogue.keep(u"0000000000000001"_s, 40, 100);
        QTRY_COMPARE(server.held.size(), 1);
        catalogue.keep(u"0000000000000001"_s, 50, 100);
        server.held[0]->write(httpResponse({}, "500 Internal Server Error"));
        QTRY_VERIFY(!catalogue.sending());
        server.silent = false;
        catalogue.send();
        QTRY_VERIFY(!catalogue.sending());
        QCOMPARE(server.bodies.size(), 2);
        QCOMPARE(unaged(server.bodies[1]), R"({"duration":100,"position":50})");
    }

    void a_position_refused_is_dropped_and_the_list_is_read()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        catalogue.keep(u"0000000000000001"_s, 40, 100);
        catalogue.refresh();
        QTRY_COMPARE(server.held.size(), 1);
        // The file was renamed while it played.
        server.held[0]->write(httpResponse({}, "404 Not Found"));
        QTRY_COMPARE(server.requests.size(), 2);
        QCOMPARE(server.requests.last(), "GET /videos HTTP/1.1");
        catalogue.send();
        QVERIFY(!catalogue.sending());
    }

    void a_position_hung_up_on_is_sent_once_more_and_at_once()
    {
        FileServer server({});
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        // Qt tries a request again by itself: how often is measured, not supposed.
        server.hangUps = 1000;
        QNetworkAccessManager network;
        network.setProxy(QNetworkProxy::NoProxy);
        QNetworkRequest request(server.url(u"/videos/0000000000000001/progress"_s));
        request.setHeader(QNetworkRequest::ContentTypeHeader, u"application/json"_s);
        const std::unique_ptr<QNetworkReply> alone(network.put(request, QByteArray("{}")));
        QTRY_VERIFY(alone->isFinished());
        QCOMPARE(alone->error(), QNetworkReply::RemoteHostClosedError);
        const int tries = 1000 - server.hangUps;

        // Hung up on for one whole request: the second chance arrives.
        server.requests.clear();
        server.hangUps = tries;
        Catalogue catalogue;
        catalogue.keep(u"0000000000000001"_s, 40, 100);
        QTRY_VERIFY(!catalogue.sending());
        QCOMPARE(server.requests.size(), tries + 1);

        // Hung up on every time: given up after the second, and kept.
        server.requests.clear();
        server.hangUps = 1000;
        catalogue.keep(u"0000000000000001"_s, 50, 100);
        QTRY_VERIFY(!catalogue.sending());
        QVERIFY(server.requests.size() <= 2 * tries);
        server.hangUps = 0;
        catalogue.send();
        QTRY_VERIFY(!catalogue.sending());
        QCOMPARE(unaged(server.bodies.last()), R"({"duration":100,"position":50})");
    }

    void a_list_being_loaded_aloud_is_not_asked_again_without_a_word()
    {
        FakeServer server;
        qputenv("FLOW_SERVER", server.address());
        Catalogue catalogue;
        catalogue.reload();
        QTRY_COMPARE(server.sockets.size(), 1);
        catalogue.refresh();
        server.sockets[0]->write(httpResponse({}, "500 Internal Server Error"));
        QTRY_VERIFY(!catalogue.loading());
        QCOMPARE(catalogue.error(), u"Le serveur a répondu 500."_s);
    }

    void a_damaged_progress_database_is_said_in_french()
    {
        const QString said = errorFor(httpResponse(
            R"({"error":"the progress database, flow.db in the data folder, cannot be read"})",
            "503 Service Unavailable"));
        QVERIFY2(said.startsWith(u"La base de progression"_s), qPrintable(said));
        QVERIFY(said.contains(u"flow.db"_s));
    }

    void the_progress_follows_what_is_told()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        QSignalSpy progress(&catalogue, &Catalogue::progressChanged);
        const QString id = u"0123456789abcdef"_s;
        catalogue.keep(id, 40, 100);
        QCOMPARE(catalogue.progress().value(id).toMap().value(u"position"_s), 40.0);
        catalogue.keep(id, 29, 100);
        QCOMPARE(progress.size(), 1);
        catalogue.keep(id, 91, 100);
        QVERIFY(catalogue.progress().isEmpty());
        QCOMPARE(progress.size(), 2);
    }

    void past_its_end_credits_a_video_is_seen()
    {
        FileServer server({});
        server.others["/videos"] =
            R"({"videos":[{"id":"0000000000000001","name":"a","seenFrom":95},)"
            R"({"id":"0000000000000002","name":"b","seenFrom":40}]})";
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        catalogue.reload();
        QTRY_VERIFY(!catalogue.loading());
        const QString marked = u"0000000000000001"_s;
        const QString early = u"0000000000000002"_s;
        QCOMPARE(catalogue.seenFrom(marked), 95.0);
        QCOMPARE(catalogue.seenFrom(u"0000000000000003"_s), 0.0);
        server.silent = true;
        catalogue.keep(marked, 95, 100);
        QVERIFY(catalogue.progress().contains(marked));
        catalogue.keep(marked, 96, 100);
        QVERIFY(catalogue.progress().isEmpty());
        // Before half the duration: ignored.
        catalogue.keep(early, 60, 100);
        QVERIFY(catalogue.progress().contains(early));
        catalogue.keep(early, 91, 100);
        QVERIFY(catalogue.progress().isEmpty());
    }

    void a_list_asked_before_a_position_left_is_asked_again()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        catalogue.refresh();
        QTRY_COMPARE(server.held.size(), 1);
        catalogue.keep(u"0123456789abcdef"_s, 40, 100);
        QVERIFY(!catalogue.loading());
        QTRY_COMPARE(server.held.size(), 2);
        server.held[1]->write(httpResponse({}, "204 No Content"));
        QTRY_COMPARE(server.requests.size(), 3);
        QCOMPARE(server.requests.last(), "GET /videos HTTP/1.1");
    }

    void a_position_not_taken_is_not_followed_by_the_list()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        catalogue.keep(u"0123456789abcdef"_s, 40, 100);
        catalogue.refresh();
        QTRY_COMPARE(server.held.size(), 1);
        server.held[0]->write(httpResponse({}, "500 Internal Server Error"));
        QTRY_VERIFY(!catalogue.sending());
        QVERIFY(!catalogue.loading());
        QCOMPARE(catalogue.progress().size(), 1);
    }

    void an_answer_to_a_position_has_its_bounds()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        const QString id = u"0123456789abcdef"_s;
        // Too big, long before the time given.
        Catalogue catalogue;
        catalogue.keep(id, 40, 100);
        QTRY_COMPARE(server.held.size(), 1);
        server.held[0]->write("HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\n"
                              + QByteArray(100000, 'a'));
        QTRY_VERIFY_WITH_TIMEOUT(!catalogue.sending(), 10000);
        // And never ending, a byte at a time.
        Catalogue hurried(nullptr, 1s);
        hurried.keep(id, 40, 100);
        QTRY_COMPARE(server.held.size(), 2);
        server.held[1]->write("HTTP/1.1 200 OK\r\nContent-Length: 100000\r\n\r\n");
        QTimer trickle;
        connect(&trickle, &QTimer::timeout, this, [&] {
            if (server.held[1])
                server.held[1]->write(" ");
        });
        trickle.start(20);
        QTRY_VERIFY_WITH_TIMEOUT(!hurried.sending(), 10000);
    }

    void reading_the_list_again_is_done_without_a_word()
    {
        const QByteArray before = R"({"videos":[{"id":"0123456789abcdef","name":"a"}]})";
        FileServer server({});
        server.others["/videos"] = before;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Catalogue catalogue;
        catalogue.reload();
        QTRY_VERIFY(!catalogue.loading());
        QSignalSpy videos(&catalogue, &Catalogue::videosChanged);
        QSignalSpy progress(&catalogue, &Catalogue::progressChanged);

        server.others["/videos"] = R"({"videos":[{"id":"0123456789abcdef","name":"a",)"
                                   R"("progress":{"position":40,"duration":100}}]})";
        catalogue.refresh();
        QTRY_COMPARE(progress.size(), 1);
        QCOMPARE(videos.size(), 0);

        server.refusal = httpResponse({}, "500 Internal Server Error");
        catalogue.refresh();
        QTRY_VERIFY(!catalogue.loading());
        QCOMPARE(catalogue.error(), QString());
        QCOMPARE(catalogue.videos().size(), 1);
        QCOMPARE(catalogue.progress().size(), 1);
    }

    void an_answer_too_big_is_refused()
    {
        const QByteArray body = R"({"videos":[]})" + QByteArray(8 * 1024 * 1024, ' ');
        QCOMPARE(errorFor(httpResponse(body)), u"La réponse du serveur est trop grosse."_s);
    }
};

QTEST_GUILESS_MAIN(CatalogueTest)
#include "catalogue_test.moc"
