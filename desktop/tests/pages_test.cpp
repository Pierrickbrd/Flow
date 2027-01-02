#include "correction.h"
#include "fileserver.h"
#include "images.h"
#include "pages.h"

#include <QBuffer>
#include <QImage>
#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkProxy>
#include <QNetworkReply>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QRegularExpression>
#include <QSignalSpy>
#include <QTest>

#include <algorithm>
#include <memory>

using namespace Qt::StringLiterals;
using namespace std::chrono_literals;

namespace {

const QByteArray home = R"({"featured":[],"resume":[{"title":"Le Phare"}],"next":[],"recent":[]})";
const QByteArray film = R"({"id":"movie-7","title":"Le Phare","seasons":[],"cast":[{"name":"A"}],)"
                        R"("genres":["Drame"],"creators":[]})";

QByteArray worksOf(const QByteArray &title)
{
    return R"({"works":[{"id":"movie-7","title":")" + title + R"("}]})";
}

QString titleIn(const ServerPage &page, const QString &list)
{
    return page.answer().value(list).toList().value(0).toMap().value(u"title"_s).toString();
}

QByteArray picture()
{
    QImage image(4, 2, QImage::Format_RGB32);
    image.fill(Qt::red);
    QByteArray bytes;
    QBuffer buffer(&bytes);
    image.save(&buffer, "PNG");
    return bytes;
}

} // namespace

// Against a socket of this machine: nothing leaves it.
class PagesTest : public QObject
{
    Q_OBJECT

private:
    // A reply as the engine would ask for it, once finished.
    static std::unique_ptr<QNetworkReply> fetched(const QUrl &url,
                                                  std::chrono::milliseconds time = Server::longest)
    {
        ImageAccessFactory factory(time);
        QNetworkAccessManager *access = factory.create(nullptr);
        std::unique_ptr<QNetworkReply> reply(access->get(QNetworkRequest(url)));
        [&] { QTRY_VERIFY_WITH_TIMEOUT(reply->isFinished(), patience); }();
        reply->setParent(nullptr);
        access->deleteLater();
        return reply;
    }

    // What `ask` ends on, against a server answering `reply`.
    template <typename Ask>
    static QString errorFor(const QByteArray &reply, Ask ask)
    {
        FakeServer server(reply);
        qputenv("FLOW_SERVER", server.address());
        ServerPage page;
        ask(page);
        [&] { QTRY_VERIFY_WITH_TIMEOUT(!page.loading(), patience); }();
        return page.error();
    }

private slots:
    void cleanup() { qunsetenv("FLOW_SERVER"); }

    void each_page_is_asked_at_its_address()
    {
        FileServer server({});
        server.others = {
            {"/home", home},
            {"/home?category=films", home},
            {"/works/filters?category=animes", R"({"genres":["Drame"],"years":[1999]})"},
            {"/works", worksOf("a")},
            {"/works?category=series&genre=Com%C3%A9die%20%26%20C%2B%2B&year=1999&unseen=true"
             "&sort=added&q=100%25%20%23",
             worksOf("b")},
            {"/works/movie-7", film},
            {"/search?type=tv&q=L%27%C3%A9t%C3%A9%3F",
             R"({"results":[{"work":"tv-3","title":"c"}]})"}};
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        ServerPage page;
        QSignalSpy loading(&page, &ServerPage::loadingChanged);
        const auto done = [&] { return QTest::qWaitFor([&] { return !page.loading(); }); };

        page.home();
        QVERIFY(page.loading());
        QVERIFY(done());
        QCOMPARE(loading.size(), 2);
        QCOMPARE(page.error(), QString());
        QCOMPARE(titleIn(page, u"resume"_s), u"Le Phare"_s);
        page.home(u"films"_s);
        QVERIFY(done());
        QCOMPARE(page.error(), QString());
        page.filters(u"animes"_s);
        QVERIFY(done());
        QCOMPARE(page.answer().value(u"years"_s).toList(), QVariantList{1999});
        page.works();
        QVERIFY(done());
        QCOMPARE(titleIn(page, u"works"_s), u"a"_s);
        page.works({{u"category"_s, u"series"_s}, {u"genre"_s, u"Comédie & C++"_s},
                    {u"year"_s, 1999}, {u"unseen"_s, true}, {u"sort"_s, u"added"_s},
                    {u"q"_s, u"100% #"_s}, {u"stranger"_s, u"x"_s}});
        QVERIFY(done());
        QCOMPARE(titleIn(page, u"works"_s), u"b"_s);
        page.work(u"movie-7"_s);
        QVERIFY(done());
        QCOMPARE(page.answer().value(u"title"_s), u"Le Phare"_s);
        page.search(u"tv"_s, u"L'été?"_s);
        QVERIFY(done());
        QCOMPARE(titleIn(page, u"results"_s), u"c"_s);
        QCOMPARE(server.requests.size(), 7);
    }

    void the_last_page_asked_wins()
    {
        FakeServer server;
        qputenv("FLOW_SERVER", server.address());
        ServerPage page;
        page.work(u"tv-1"_s);
        QTRY_COMPARE(server.sockets.size(), 1);
        page.work(u"movie-7"_s);
        QTRY_COMPARE(server.sockets.size(), 2);
        QTRY_VERIFY(!server.sockets[0]
                    || server.sockets[0]->state() == QAbstractSocket::UnconnectedState);
        QVERIFY(page.loading());
        server.sockets[1]->write(httpResponse(film));
        QTRY_VERIFY(!page.loading());
        QCOMPARE(page.error(), QString());
        QCOMPARE(page.answer().value(u"id"_s), u"movie-7"_s);
    }

    void a_page_left_is_not_heard_of()
    {
        FakeServer server;
        qputenv("FLOW_SERVER", server.address());
        auto page = std::make_unique<ServerPage>();
        QSignalSpy answers(page.get(), &ServerPage::answerChanged);
        page->home();
        QTRY_COMPARE(server.sockets.size(), 1);
        page->clear();
        QVERIFY(!page->loading());
        QTRY_VERIFY(!server.sockets[0]
                    || server.sockets[0]->state() == QAbstractSocket::UnconnectedState);
        QCOMPARE(answers.size(), 0);
        page->reload();
        QVERIFY(!page->loading());

        page->home();
        QTRY_COMPARE(server.sockets.size(), 2);
        page.reset();
        QTRY_VERIFY(!server.sockets[1]
                    || server.sockets[1]->state() == QAbstractSocket::UnconnectedState);
    }

    void the_same_page_keeps_what_it_shows_until_the_answer()
    {
        FileServer server({});
        server.others = {{"/works", worksOf("a")}, {"/works?genre=Drame", worksOf("b")}};
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        ServerPage page;
        page.works();
        QTRY_COMPARE(titleIn(page, u"works"_s), u"a"_s);
        QSignalSpy answers(&page, &ServerPage::answerChanged);

        page.reload();
        QCOMPARE(titleIn(page, u"works"_s), u"a"_s);
        QTRY_VERIFY(!page.loading());
        QCOMPARE(answers.size(), 0);

        page.works({{u"genre"_s, u"Drame"_s}});
        QCOMPARE(titleIn(page, u"works"_s), u"a"_s);
        QTRY_COMPARE(titleIn(page, u"works"_s), u"b"_s);

        server.refusal = httpResponse({}, "500 Internal Server Error");
        page.reload();
        QTRY_VERIFY(!page.loading());
        QCOMPARE(page.error(), u"Le serveur a répondu 500."_s);
        QCOMPARE(titleIn(page, u"works"_s), u"b"_s);

        // Of another category, it is another page.
        page.works({{u"category"_s, u"films"_s}});
        QCOMPARE(page.error(), QString());
        QVERIFY(page.answer().isEmpty());
        QCOMPARE(answers.size(), 2);
    }

    void a_work_that_is_gone_is_no_longer_shown()
    {
        FileServer server({});
        server.others = {{"/works/movie-7", film}};
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        ServerPage page;
        page.work(u"movie-7"_s);
        QTRY_VERIFY(!page.answer().isEmpty());
        server.refusal = httpResponse({}, "503 Service Unavailable");
        page.reload();
        QTRY_VERIFY(!page.loading());
        QVERIFY(!page.answer().isEmpty());
        server.refusal = httpResponse({}, "404 Not Found");
        page.reload();
        QTRY_VERIFY(!page.loading());
        QVERIFY(page.answer().isEmpty());
        QCOMPARE(page.error(), u"Ce titre n’est pas dans la bibliothèque."_s);
    }

    void what_is_no_identifier_is_not_asked()
    {
        FakeServer server(httpResponse(film));
        qputenv("FLOW_SERVER", server.address());
        const QString unknown = u"Ce titre n’est pas dans la bibliothèque."_s;
        ServerPage page;
        page.work(u"movie-7"_s);
        QTRY_VERIFY(!page.answer().isEmpty());
        for (const QString &id : {u""_s, u"movie-"_s, u"movie-7/../.."_s, u"filters"_s,
                                  u"tv-1?a"_s, u"movie-7\n"_s, u"movie-٣"_s}) {
            page.work(id);
            QVERIFY(!page.loading());
            QCOMPARE(page.error(), unknown);
            QVERIFY(page.answer().isEmpty());
        }
        Correction correction;
        QSignalSpy failed(&correction, &Correction::failed);
        correction.send(u"../health"_s, u"movie-7"_s);
        correction.send(u"0123456789abcdef"_s, u"movie"_s);
        correction.send(u"0123456789abcdef"_s, {});
        QCOMPARE(failed.size(), 3);
        QVERIFY(!correction.sending());
        QCOMPARE(server.requests.size(), 1);
    }

    void a_malformed_answer_is_said()
    {
        const QString unreadable = u"La réponse du serveur est illisible."_s;
        const auto home = [](ServerPage &page) { page.home(); };
        const auto works = [](ServerPage &page) { page.works(); };
        const auto filters = [](ServerPage &page) { page.filters(); };
        const auto search = [](ServerPage &page) { page.search(u"tv"_s, u"a"_s); };
        const auto work = [](ServerPage &page) { page.work(u"movie-7"_s); };
        for (const QByteArray &body :
             {QByteArray("<html>"), QByteArray("[]"), QByteArray("{}"), QByteArray(),
              QByteArray(R"({"featured":[],"resume":[],"next":[1],"recent":[]})")})
            QCOMPARE(errorFor(httpResponse(body), home), unreadable);
        QCOMPARE(errorFor(httpResponse(R"({"works":{}})"), works), unreadable);
        QCOMPARE(errorFor(httpResponse(R"({"works":[null]})"), works), unreadable);
        QCOMPARE(errorFor(httpResponse(R"({"works":[],"files":7})"), works), unreadable);
        QCOMPARE(errorFor(httpResponse(R"({"works":[],"files":[{}]})"), works), QString());
        QCOMPARE(errorFor(httpResponse(R"({"genres":[1],"years":[]})"), filters), unreadable);
        QCOMPARE(errorFor(httpResponse(R"({"genres":[],"years":["a"]})"), filters), unreadable);
        QCOMPARE(errorFor(httpResponse(R"({"results":"a"})"), search), unreadable);
        // Another than the one asked, or with seasons that cannot be gone through.
        QCOMPARE(errorFor(httpResponse(QByteArray(film).replace("movie-7", "movie-8")), work),
                 unreadable);
        QCOMPARE(errorFor(httpResponse(QByteArray(film).replace(R"("cast":[)", R"("cast":[3,)")),
                          work),
                 unreadable);
        QCOMPARE(errorFor(httpResponse(QByteArray(film).replace(R"(["Drame"])", "null")), work),
                 unreadable);
        QCOMPARE(errorFor(httpResponse(QByteArray(film).replace(R"("seasons":[)",
                                                                R"("seasons":[{"episodes":3})")),
                          work),
                 unreadable);
        QCOMPARE(errorFor(httpResponse(QByteArray(film).replace(
                              R"("seasons":[)", R"("seasons":[{"episodes":[{}]})")),
                          work),
                 QString());
    }

    void a_failure_is_said_in_words_of_its_page()
    {
        const QByteArray said = R"({"error":"no"})";
        const QByteArray away = httpResponse(said, "503 Service Unavailable");
        const QByteArray missing = httpResponse(said, "404 Not Found");
        const auto home = [](ServerPage &page) { page.home(); };
        const auto search = [](ServerPage &page) { page.search(u"tv"_s, u"a"_s); };
        const auto work = [](ServerPage &page) { page.work(u"movie-7"_s); };
        QCOMPARE(errorFor(away, home), u"Le serveur ne peut pas lire sa bibliothèque : no"_s);
        QCOMPARE(errorFor(away, search), u"La recherche sur TMDB est impossible pour l’instant."_s);
        QCOMPARE(errorFor(httpResponse(R"({"error":"the server has no TMDB token: nothing"})",
                                       "503 Service Unavailable"),
                          search),
                 u"Le serveur n’a pas de jeton TMDB : aucun titre ne peut être cherché."_s);
        QCOMPARE(errorFor(missing, work), u"Ce titre n’est pas dans la bibliothèque."_s);
        QCOMPARE(errorFor(missing, home), u"no"_s);
    }

    void an_answer_has_its_bounds()
    {
        QCOMPARE(errorFor(httpResponse(home + QByteArray(Server::maxAnswer, ' ')),
                          [](ServerPage &page) { page.home(); }),
                 u"La réponse du serveur est trop grosse."_s);
        FakeServer server;
        qputenv("FLOW_SERVER", server.address());
        ServerPage page(nullptr, 100ms);
        page.home();
        QTRY_VERIFY(!page.loading());
        QCOMPARE(page.error(), Server::unreachable());
    }

    void neither_a_redirect_nor_a_proxy_is_followed()
    {
        FakeServer elsewhere(httpResponse(home));
        QCOMPARE(errorFor(httpResponse("", "302 Found",
                                       "Location: " + elsewhere.address() + "/home\r\n"),
                          [](ServerPage &page) { page.home(); }),
                 u"Le serveur a répondu 302."_s);
        QCOMPARE(elsewhere.requests.size(), 0);

        const QNetworkProxy before = QNetworkProxy::applicationProxy();
        QNetworkProxy::setApplicationProxy({QNetworkProxy::HttpProxy, u"127.0.0.1"_s, 1});
        // Not a loopback address to Qt, which would never take a proxy to one.
        qputenv("FLOW_SERVER", "http://0.0.0.0:" + QByteArray::number(elsewhere.serverPort()));
        ServerPage page;
        page.home();
        const bool done = QTest::qWaitFor([&] { return !page.loading(); });
        const std::unique_ptr<QNetworkReply> image = fetched(Server::image(u"a.png"_s));
        QNetworkProxy::setApplicationProxy(before);
        QVERIFY(done);
        QCOMPARE(page.error(), QString());
        QVERIFY(elsewhere.requests.first().contains("\r\nAccept-Encoding: identity\r\n"));
        QCOMPARE(image->error(), QNetworkReply::NoError);
    }

    void a_refused_address_is_said_and_nothing_is_asked()
    {
        qputenv("FLOW_SERVER", "file:///etc/passwd");
        ServerPage page;
        const QString error = page.error();
        QCOMPARE(error, Server::badAddress());
        page.home();
        page.work(u"movie-7"_s);
        page.work(u"x"_s);
        Correction correction;
        QSignalSpy failed(&correction, &Correction::failed);
        correction.send(u"0123456789abcdef"_s, u"movie-7"_s);
        QCOMPARE(failed.value(0), QVariantList{Server::badAddress()});
        page.reload();
        page.clear();
        QVERIFY(!page.loading());
        QCOMPARE(page.error(), error);
        QCOMPARE(Server::image(u"a.jpg"_s), QUrl());
    }

    void a_correction_is_told_whatever_is_read_meanwhile()
    {
        FileServer server({});
        server.silent = true;
        qputenv("FLOW_SERVER", server.url({}).toEncoded());
        Correction correction;
        QSignalSpy corrected(&correction, &Correction::corrected);
        QSignalSpy failed(&correction, &Correction::failed);
        correction.send(u"0123456789abcdef"_s, u"movie-7"_s);
        QVERIFY(correction.sending());
        // One at a time: this one is not told.
        correction.send(u"0123456789abcdef"_s, u"movie-8"_s);
        QTRY_COMPARE(server.requests.size(), 1);
        {
            ServerPage page;
            page.search(u"movie"_s, u"a"_s);
            page.reload();
            page.clear();
        }
        QTest::qWait(50);
        QVERIFY(correction.sending());
        server.held.first()->write(httpResponse({}, "204 No Content"));
        QTRY_COMPARE(corrected.size(), 1);
        QCOMPARE(corrected.first(), QVariantList{u"movie-7"_s});
        QVERIFY(!correction.sending());
        QCOMPARE(failed.size(), 0);
        QCOMPARE(server.requests.first(), "PUT /videos/0123456789abcdef/work HTTP/1.1"_ba);
        QCOMPARE(QJsonDocument::fromJson(server.bodies.first()).object(),
                 QJsonObject({{u"work"_s, u"movie-7"_s}}));
        QCOMPARE(std::ranges::count_if(server.requests, [](const QByteArray &request) {
                     return request.startsWith("PUT ");
                 }), 1);
    }

    void a_correction_that_is_not_kept_says_why_in_french()
    {
        const auto errorAfter = [](const QByteArray &reply, std::chrono::milliseconds time) {
            FakeServer server(reply);
            qputenv("FLOW_SERVER", server.address());
            Correction correction(nullptr, time);
            QSignalSpy corrected(&correction, &Correction::corrected);
            QSignalSpy failed(&correction, &Correction::failed);
            correction.send(u"0123456789abcdef"_s, u"tv-1"_s);
            [&] { QTRY_COMPARE_WITH_TIMEOUT(failed.size(), 1, patience); }();
            return corrected.isEmpty() ? failed.value(0).value(0).toString() : QString();
        };
        const auto errorFor = [&](const QByteArray &status, const QByteArray &said = "in English") {
            return errorAfter(httpResponse(R"({"error":")" + said + R"("})", status),
                              Server::longest);
        };
        QCOMPARE(errorFor("400 Bad Request"), u"Ce titre ne convient pas à ce fichier."_s);
        QCOMPARE(errorFor("404 Not Found"), u"Ce fichier n’est plus dans la bibliothèque."_s);
        QCOMPARE(errorFor("409 Conflict"),
                 u"Le nom de ce fichier n’est pas reconnu : il faut d’abord le renommer."_s);
        QCOMPARE(errorFor("503 Service Unavailable"),
                 u"La correction n’a pas été gardée, le serveur répond : in English"_s);
        QVERIFY(errorFor("503 Service Unavailable", "flow.db").startsWith(u"La base de progression"));
        QVERIFY(errorFor("403 Forbidden").startsWith(u"Le serveur a refusé la demande"));
        for (const QByteArray &status : {"200 OK"_ba, "500 Internal Server Error"_ba})
            QCOMPARE(errorFor(status),
                     u"La correction n’a pas été gardée : le serveur a répondu %1."_s.arg(
                         QString::fromUtf8(status.first(3))));
        QCOMPARE(errorAfter({}, 100ms), Server::unreachable());
    }

    void an_image_has_an_address_by_its_name_only()
    {
        qputenv("FLOW_SERVER", "http://127.0.0.1:9");
        QCOMPARE(Server::image(u"aZ9.jpg"_s), QUrl(u"http://127.0.0.1:9/images/aZ9.jpg"_s));
        QCOMPARE(Server::image(u"b.png"_s), QUrl(u"http://127.0.0.1:9/images/b.png"_s));
        for (const QString &name :
             {u""_s, u".jpg"_s, u"a.svg"_s, u"a.jpg\n"_s, u"../a.jpg"_s, u"/a.jpg"_s, u"é.jpg"_s,
              u"a.jpg?b"_s, u"http://127.0.0.1/a.jpg"_s, QString(65, u'a') + u".jpg"_s})
            QVERIFY2(Server::image(name).isEmpty(), qPrintable(name));
    }

    void the_engine_reaches_the_images_of_the_server_only()
    {
        FakeServer server(httpResponse("image"));
        FakeServer elsewhere(httpResponse("stranger"));
        qputenv("FLOW_SERVER", server.address());
        QCOMPARE(fetched(Server::image(u"a.jpg"_s))->readAll(), "image"_ba);
        QVERIFY(server.requests.first().startsWith("GET /images/a.jpg HTTP/1.1\r\n"));
        QVERIFY(server.requests.first().contains("\r\nAccept-Encoding: identity\r\n"));

        const QString here = QString::fromUtf8(server.address());
        const QString there = QString::fromUtf8(elsewhere.address());
        for (const QString &url :
             {there + u"/images/a.jpg"_s, here + u"/videos"_s, here + u"/images/a.jpg?b=1"_s,
              here + u"/videos/a.jpg"_s, here + u"/images/a/b.jpg"_s, u"file:///images/a.jpg"_s,
              u"http://me@127.0.0.1:%1/images/a.jpg"_s.arg(server.serverPort())})
            QVERIFY2(fetched(QUrl(url))->error() != QNetworkReply::NoError, qPrintable(url));
        ImageAccessFactory factory;
        const std::unique_ptr<QNetworkAccessManager> access(factory.create(nullptr));
        const QNetworkRequest told(Server::image(u"a.jpg"_s));
        const QNetworkReply *post = access->post(told, "x"_ba);
        QTRY_VERIFY(post->isFinished());
        QVERIFY(post->error() != QNetworkReply::NoError);
        QCOMPARE(server.requests.size(), 1);

        server.reply = httpResponse("", "302 Found",
                                    "Location: " + elsewhere.address() + "/images/a.jpg\r\n");
        QCOMPARE(fetched(Server::image(u"a.jpg"_s))->readAll(), QByteArray());
        QCOMPARE(elsewhere.requests.size(), 0);
    }

    void an_image_has_its_bounds()
    {
        FakeServer server(httpResponse(QByteArray(Server::maxAnswer + 1, 'a')));
        qputenv("FLOW_SERVER", server.address());
        const std::unique_ptr<QNetworkReply> big = fetched(Server::image(u"a.jpg"_s));
        QVERIFY(big->property("tooBig").toBool());
        QVERIFY(big->error() != QNetworkReply::NoError);
        server.reply.clear();
        QVERIFY(fetched(Server::image(u"a.jpg"_s), 100ms)->property("late").toBool());
    }

    // Through a real Image, which loads on a thread of the engine's.
    void an_image_not_there_yet_is_asked_again()
    {
        FakeServer server(httpResponse(R"({"error":"no such image"})", "404 Not Found"));
        qputenv("FLOW_SERVER", server.address());
        ImageAccessFactory factory;
        QQmlEngine engine;
        engine.setNetworkAccessManagerFactory(&factory);
        qmlRegisterSingletonType<Server>("Flow", 1, 0, "Server",
                                         [](QQmlEngine *, QJSEngine *) { return new Server; });
        QQmlComponent component(&engine);
        component.setData("import QtQuick\nimport Flow\n"
                          "Image { property string name; source: Server.image(name)\n"
                          "property url none: Server.image(null) }",
                          {});
        const std::unique_ptr<QObject> image(component.create());
        QVERIFY2(image, qPrintable(component.errorString()));
        QCOMPARE(image->property("none").toUrl(), QUrl());
        QCOMPARE(server.requests.size(), 0);
        const auto is = [&image](int status) {
            return image->property("status").toInt() == status;
        };
        constexpr int ready = 1;
        constexpr int failed = 3;

        QTest::ignoreMessage(QtWarningMsg, QRegularExpression(u"Error transferring"_s));
        image->setProperty("name", u"a.png"_s);
        QTRY_VERIFY_WITH_TIMEOUT(is(failed), patience);
        server.reply = httpResponse(picture());
        image->setProperty("name", QString());
        image->setProperty("name", u"a.png"_s);
        QTRY_VERIFY_WITH_TIMEOUT(is(ready), patience);
        QCOMPARE(server.requests.size(), 2);
    }
};

QTEST_MAIN(PagesTest)
#include "pages_test.moc"
