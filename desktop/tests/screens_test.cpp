#include "catalogue.h"
#include "fileserver.h"
#include "player.h"

#include <mpv/client.h>

#include <QAccessible>
#include <QBuffer>
#include <QFile>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlApplicationEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QRegularExpression>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

#include <algorithm>
#include <numeric>

using namespace Qt::StringLiterals;

namespace {

// A minute of one grey, uncompressed: no media file has to live in the repository.
QByteArray film(char luma, int seconds = 60)
{
    constexpr int width = 160;
    constexpr int height = 90;
    const QByteArray frame = "FRAME\n" + QByteArray(width * height, luma)
        + QByteArray(width * height / 2, char(128));
    return "YUV4MPEG2 W160 H90 F5:1 Ip A1:1 C420jpeg\n" + frame.repeated(seconds * 5);
}

// The rows of a page, as the server composes them.
QByteArray home(const QJsonArray &resume = {}, const QJsonArray &next = {},
                const QJsonArray &recent = {}, const QJsonArray &featured = {})
{
    return QJsonDocument(QJsonObject{{u"featured"_s, featured}, {u"resume"_s, resume},
                                     {u"next"_s, next}, {u"recent"_s, recent}}).toJson();
}

// A card of "Reprendre la lecture" or "À suivre": an episode, or a film without a number.
QJsonObject started(const QString &video, const QString &title, int position, int duration,
                    const QJsonValue &episode = {})
{
    const bool film = episode.isNull();
    return {{u"video"_s, video}, {u"workId"_s, u"tv-1"_s},
            {u"category"_s, film ? u"films"_s : u"series"_s}, {u"title"_s, title},
            {u"year"_s, 2019}, {u"folder"_s, {}}, {u"season"_s, film ? QJsonValue() : 2},
            {u"episode"_s, episode}, {u"episodeTitle"_s, film ? QJsonValue() : u"La crue"_s},
            {u"image"_s, {}}, {u"position"_s, position}, {u"duration"_s, duration}};
}

QJsonObject added(const QString &id, const QString &title)
{
    return {{u"id"_s, id}, {u"title"_s, title}, {u"year"_s, 2021}, {u"poster"_s, {}}};
}

// The works of a grid, by number.
QByteArray works(const QList<int> &numbers)
{
    QJsonArray shown;
    for (const int number : numbers) {
        QJsonObject work = added(u"movie-%1"_s.arg(number), u"Film %1"_s.arg(number));
        work[u"seen"_s] = number == 2;
        shown.append(work);
    }
    return QJsonDocument(QJsonObject{{u"works"_s, shown}}).toJson();
}

QList<int> upTo(int last)
{
    QList<int> numbers(last);
    std::iota(numbers.begin(), numbers.end(), 1);
    return numbers;
}

QJsonObject featured(const QString &id, const QString &title, const QJsonValue &resume)
{
    return {{u"id"_s, id}, {u"category"_s, u"series"_s}, {u"title"_s, title}, {u"year"_s, 2005},
            {u"rating"_s, 8.25}, {u"genres"_s, QJsonArray{u"Drame"_s, u"Mystère"_s}},
            {u"certification"_s, u"12"_s}, {u"seasons"_s, 2}, {u"endYear"_s, 2020},
            {u"overview"_s, u"Une ville sous la brume."_s}, {u"backdrop"_s, QString()},
            {u"logo"_s, {}}, {u"resume"_s, resume}};
}

// A work whole, as its page asks for it.
QByteArray whole(QJsonObject work, const QJsonObject &more = {})
{
    const QJsonArray cast{QJsonObject{{u"name"_s, u"Ada Brisant"_s}, {u"character"_s, u"La gardienne"_s},
                                      {u"profile"_s, {}}},
                          QJsonObject{{u"name"_s, u"Élie Marnier"_s}, {u"character"_s, u"Le passeur"_s},
                                      {u"profile"_s, {}}}};
    work.insert(u"cast"_s, cast);
    work.insert(u"creators"_s, QJsonArray{u"Lise Ormeau"_s});
    work.insert(u"poster"_s, {});
    work.insert(u"runtime"_s, {});
    work.insert(u"seasons"_s, QJsonArray());
    work.insert(u"openSeason"_s, work[u"resume"_s][u"season"_s]);
    for (auto it = more.begin(); it != more.end(); ++it)
        work.insert(it.key(), it.value());
    return QJsonDocument(work).toJson();
}

// On the disk when it has a video.
QJsonObject episode(int number, const QString &title, const QJsonValue &video,
                    const QJsonValue &progress = {}, bool seen = false)
{
    return {{u"number"_s, number}, {u"title"_s, title}, {u"overview"_s, u"Le phare s’éteint."_s},
            {u"still"_s, {}}, {u"runtime"_s, 42}, {u"airDate"_s, u"2006-09-28"_s},
            {u"video"_s, video}, {u"progress"_s, progress}, {u"seen"_s, seen}};
}

QJsonObject season(int number, const QString &title, const QJsonArray &episodes, bool onDisk = true,
                   int seen = 0)
{
    return {{u"number"_s, number}, {u"title"_s, title}, {u"onDisk"_s, onDisk},
            {u"seenEpisodes"_s, seen}, {u"episodes"_s, episodes}};
}

QJsonObject left(int position, int duration)
{
    return {{u"position"_s, position}, {u"duration"_s, duration}};
}

const QString first = u"0000000000000001"_s;
const QString second = u"0000000000000002"_s;
// The search that finds both films.
const QByteArray found = "/works?q=i";

// Two films, light then dark, under names only plain text shows as they are.
class Library : public FileServer
{
public:
    Library() : FileServer({})
    {
        others = {{"/videos/0000000000000001/file", film(char(200))},
                  {"/videos/0000000000000002/file", film(char(100))},
                  {"/videos",
                   R"({"videos":[{"id":"0000000000000001","name":"<b>Clair</b>","folder":"Films"},)"
                   R"({"id":"0000000000000002","name":"Sombre","folder":"Animés"}],)"
                   R"("skipped":["Perdu","Illisible"]})"},
                  {found, R"({"works":[],"files":[)"
                          R"({"video":"0000000000000001","title":"<b>Clair</b>","folder":"Films"},)"
                          R"({"video":"0000000000000002","title":"Sombre","folder":"Animés"}]})"},
                  {"/home", home()}};
        for (const QByteArray &category : {"films"_ba, "series"_ba, "animes"_ba}) {
            others["/home?category=" + category] = home();
            others["/works?category=" + category + "&sort=title"] = works({});
            others["/works/filters?category=" + category] = R"({"genres":[],"years":[]})";
        }
        qputenv("FLOW_SERVER", url({}).toEncoded());
    }
};

// The application's own window, without its sound.
class Screens
{
public:
    explicit Screens(const QStringList &paths = {})
    {
        engine.setInitialProperties({{u"paths"_s, paths}});
        engine.load(QUrl(u"qrc:/qt/qml/Flow/Main.qml"_s));
        window = qobject_cast<QQuickWindow *>(engine.rootObjects().value(0));
        player = window->findChild<Player *>();
        mpv_set_property_string(player->handle().get(), "ao", "null");
        // libmpv's usual scalers can come out black or garbled with Mesa's llvmpipe, in any window
        // and without Qt too; these come out right, and graphics cards draw both.
        for (const char *scaler : {"scale", "cscale"})
            mpv_set_property_string(player->handle().get(), scaler, "bilinear");
        window->resize(960, 720);
        window->requestActivate();
        active = QTest::qWaitForWindowActive(window);
    }

    // What is on the screen and holds this text, or is named so.
    QQuickItem *showing(const QString &text) const { return find(window->contentItem(), text); }

    // Whether a position is still on its way.
    bool sending() const { return window->findChild<Catalogue *>()->sending(); }

    void press(Qt::Key key) const { QTest::keyClick(window, key); }

    void type(const QByteArray &text) const
    {
        for (const char key : text)
            QTest::keyClick(window, key);
    }

    void click(const QString &text) const
    {
        // Drawn first: a Column places what it holds only then, and the click would miss it.
        window->grabWindow();
        const QQuickItem *item = showing(text);
        QVERIFY2(item, qPrintable(text));
        QTest::mouseClick(window, Qt::LeftButton, {},
                          item->mapToScene(item->boundingRect().center()).toPoint());
    }

    // What runs, the page it is in, and where it ends.
    QQuickItem *view() const { return window->findChild<QQuickItem *>(u"view"_s); }
    QQuickItem *page() const { return view()->parentItem(); }
    double end() const { return view()->property("contentHeight").toDouble() - view()->height(); }

    // Away from the middle, where the sentences are.
    int grey() const
    {
        const QImage image = window->grabWindow();
        return qGray(image.pixel(image.width() * 3 / 4, image.height() / 3));
    }

    QQmlApplicationEngine engine;
    QQuickWindow *window = nullptr;
    Player *player = nullptr;
    bool active = false;

private:
    static QQuickItem *find(QQuickItem *item, const QString &text)
    {
        if (!item->isVisible())
            return nullptr;
        if (item->objectName() == text || item->property("text").toString().contains(text))
            return item;
        const QList<QQuickItem *> children = item->childItems();
        for (QQuickItem *child : children) {
            if (QQuickItem *found = find(child, text))
                return found;
        }
        return nullptr;
    }
};

// The same, where a search found both films, with the keyboard on the first.
class Listed : public Screens
{
public:
    Listed()
    {
        click(u"search"_s);
        type("i");
        QTRY_VERIFY(showing(u"Sombre"_s));
        press(Qt::Key_Down);
    }
};

const QString loading = u"Chargement…"_s;
const QString back = u"←"_s;

QByteArray poster()
{
    QImage image(20, 30, QImage::Format_RGB32);
    image.fill(Qt::darkCyan);
    QByteArray bytes;
    QBuffer buffer(&bytes);
    image.save(&buffer, "PNG");
    return bytes;
}

// What TMDB finds: a title, its original one and its year.
QJsonObject candidate(const QString &work, const QString &title, const QString &original, int year)
{
    return {{u"work"_s, work}, {u"title"_s, title}, {u"originalTitle"_s, original},
            {u"year"_s, year}, {u"overview"_s, QString()}, {u"poster"_s, u"a.jpg"_s}};
}

QByteArray candidates(const QJsonArray &results)
{
    return QJsonDocument(QJsonObject{{u"results"_s, results}}).toJson();
}

// A film whose title is to be put right, and what is found for it.
class Mistaken : public Library
{
public:
    Mistaken()
    {
        const QJsonObject resume{{u"video"_s, first}, {u"season"_s, {}}, {u"episode"_s, {}},
                                 {u"position"_s, 0}};
        others["/home"] = home({}, {}, {added(u"movie-3"_s, u"Écume"_s)});
        others["/works/movie-3"] = whole(featured(u"movie-3"_s, u"Écume"_s, resume));
        others["/search?type=movie&q=%C3%89cume"] =
            candidates({candidate(u"movie-3"_s, u"Écume"_s, u"Écume"_s, 2021),
                        candidate(u"movie-4"_s, u"<b>Écume</b> noire"_s, u"Black Foam"_s, 1984)});
        others["/images/a.jpg"] = poster();
    }

    // Whether both were sent: what comes after is not theirs.
    bool drawn() const { return requests.count("GET /images/a.jpg HTTP/1.1") == 2; }
};

// The positions told to the server so far, as sent.
QList<QByteArray> told(const FileServer &server)
{
    QList<QByteArray> bodies;
    for (qsizetype i = 0; i < server.requests.size(); ++i) {
        // Without the age, which a slow machine adds to what waited a second.
        static const QRegularExpression age(u"\"age\":\\d+,"_s);
        if (server.requests[i].startsWith("PUT "))
            bodies.append(server.requests[i].mid(4, server.requests[i].size() - 13) + ' '
                          + QString::fromUtf8(server.bodies[i]).remove(age).toUtf8());
    }
    return bodies;
}

double position(const QByteArray &body)
{
    return QJsonDocument::fromJson(body.mid(body.indexOf(' ') + 1)).object()[u"position"_s].toDouble();
}

// Plays the first film from past the seconds that are not kept, its position told and answered.
void playPastTheFirstSeconds(Screens &screens, const FileServer &server)
{
    QTRY_VERIFY(screens.showing(u"Sombre"_s));
    screens.press(Qt::Key_Return);
    QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
    screens.player->seek(35);
    QTRY_VERIFY_WITH_TIMEOUT(!told(server).isEmpty(), patience);
    QTRY_VERIFY_WITH_TIMEOUT(!screens.sending(), patience);
}

// Stops the film there: nothing more is told until something is done, the ten seconds included.
void pauseAndWait(Screens &screens, const FileServer &server)
{
    const qsizetype sent = told(server).size();
    screens.press(Qt::Key_Space);
    QTRY_VERIFY_WITH_TIMEOUT(told(server).size() > sent && !screens.sending(), patience);
}

// The first film, left in its middle.
QByteArray leftAt(int position, int duration)
{
    return R"({"videos":[{"id":"0000000000000001","name":"Clair","folder":"Films",)"
           R"("progress":{"position":)" + QByteArray::number(position) + R"(,"duration":)"
        + QByteArray::number(duration) + "}}]}";
}

} // namespace

// The real screens in a real window, against a server made of a socket on this machine.
class ScreensTest : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase()
    {
        if (QGuiApplication::platformName() == u"offscreen"_s)
            QSKIP("no screen to draw on");
    }

    // A binding loop, or a property that is not there.
    void init() { QTest::failOnWarning(QRegularExpression(u"\\.qml:"_s)); }

    void cleanup() { qunsetenv("FLOW_SERVER"); }

    void the_home_page_shows_its_rows()
    {
        Library server;
        server.others["/home"] = home({started(first, u"<b>Brume</b>"_s, 120, 1700, 20),
                                       started(second, u"Dunes"_s, 600, 9360)},
                                      {started(second, u"Marée"_s, 0, 3720, 4)},
                                      {added(u"movie-3"_s, u"Écume"_s)},
                                      {featured(u"tv-1"_s, u"Les Passeurs"_s,
                                                QJsonObject{{u"video"_s, first}, {u"season"_s, 2},
                                                            {u"episode"_s, 20},
                                                            {u"position"_s, 120}})});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Les Passeurs"_s));
        for (const QString &text :
             {u"2005 – 2020   ·   ★ 8,3   ·   2 saisons   ·   Drame, Mystère   ·   12+"_s,
              u"Une ville sous la brume."_s, u"Reprendre S2 · É20"_s, u"Reprendre la lecture"_s,
              u"<b>Brume</b>"_s, u"S2 · É20 — La crue"_s, u"27 min"_s, u"Dunes"_s, u"2 h 26"_s,
              u"À suivre"_s, u"Marée"_s, u"1 h 02"_s, u"Ajouts récents"_s, u"Écume"_s, u"2021"_s})
            QVERIFY2(screens.showing(text), qPrintable(text));
        QVERIFY(!screens.showing(loading));
        QVERIFY(!screens.showing(u"Réessayer"_s));
        // The disk is read for the list first.
        QCOMPARE(server.requests.value(0), "GET /videos HTTP/1.1"_ba);
        QCOMPARE(server.requests.value(1), "GET /home HTTP/1.1"_ba);
    }

    void a_card_plays_from_where_it_was_left()
    {
        Library server;
        server.others["/home"] = home({started(first, u"Brume"_s, 40, 60, 20)},
                                      {started(second, u"Marée"_s, 0, 60, 4)});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Brume"_s));
        screens.click(u"Brume"_s);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        // Under the name of the list, five seconds before.
        QCOMPARE(screens.player->files(), QStringList{u"<b>Clair</b>"_s});
        QVERIFY(screens.player->position() >= 34 && screens.player->position() < 39);
        screens.press(Qt::Key_Escape);

        screens.click(u"Marée"_s);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QCOMPARE(screens.player->files(), QStringList{u"Sombre"_s});
        QVERIFY(screens.player->position() < 10);
    }

    void played_again_before_the_page_is_read_it_starts_where_it_was_left()
    {
        Library server;
        server.others["/home"] = home({started(first, u"Brume"_s, 31, 60, 20)});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Brume"_s));
        screens.click(u"Brume"_s);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        screens.player->seek(45);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->position() >= 45
                                     && !screens.player->property("waiting").toBool(),
                                 patience);
        server.silent = true;
        screens.press(Qt::Key_Escape);
        server.silent = false;
        screens.click(u"Brume"_s);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QVERIFY(screens.player->position() >= 39);
    }

    void back_from_the_player_the_page_is_read_again_and_keeps_its_place()
    {
        Library server;
        QJsonArray recent;
        for (int i = 0; i < 12; ++i)
            recent.append(added(u"movie-%1"_s.arg(i), u"Titre %1"_s.arg(i)));
        const QJsonObject mist = started(first, u"Brume"_s, 40, 60, 20);
        const QJsonObject dunes = started(second, u"Dunes"_s, 31, 60);
        const QJsonObject tide = started(u"0000000000000003"_s, u"Marée"_s, 40, 60, 4);
        server.others["/home"] = home({tide}, {mist, dunes}, recent);
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Dunes"_s));
        auto *view = screens.window->findChild<QQuickItem *>(u"view"_s);
        auto *next = screens.window->findChild<QQuickItem *>(u"next"_s);
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Up);
        QTRY_VERIFY(view->property("contentY").toDouble() > 0);
        QTest::qWait(300);
        const double place = view->property("contentY").toDouble();
        screens.press(Qt::Key_Right);
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QCOMPARE(screens.player->files(), QStringList{u"Sombre"_s});

        const qsizetype asked = server.requests.size();
        server.others["/home"] = home({tide}, {dunes, mist}, recent);
        screens.press(Qt::Key_Escape);
        QTRY_VERIFY(server.requests.size() >= asked + 2);
        QVERIFY(server.requests.mid(asked).indexOf("GET /videos HTTP/1.1")
                < server.requests.mid(asked).indexOf("GET /home HTTP/1.1"));
        // The card played is the first now, and the keyboard is still on it.
        QQuickItem *list = next->findChild<QQuickItem *>(u"list"_s);
        QTRY_COMPARE(list->property("currentIndex").toInt(), 0);
        const auto *current = list->property("currentItem").value<QQuickItem *>();
        QCOMPARE(current->property("title").toString(), u"Dunes"_s);
        QVERIFY(current->hasActiveFocus());
        QTest::qWait(300);
        QCOMPARE(view->property("contentY").toDouble(), place);
    }

    void the_keyboard_starts_on_the_first_row_and_comes_back_to_it_from_the_tabs()
    {
        Library server;
        const QJsonObject mist = started(first, u"Brume"_s, 40, 60, 20);
        const QJsonArray works{featured(u"tv-1"_s, u"Les Passeurs"_s,
                                        QJsonObject{{u"video"_s, first}, {u"season"_s, 2},
                                                    {u"episode"_s, 20}, {u"position"_s, 40}})};
        server.others["/home"] = home({mist}, {}, {}, works);
        server.others["/home?category=films"] = home({mist});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Brume"_s));
        const auto isOn = [&](const QString &title) {
            const QQuickItem *item = screens.window->activeFocusItem();
            return item && item->isVisible()
                && (item->property("text").toString() + item->property("title").toString())
                       .startsWith(title);
        };
        QTRY_VERIFY(isOn(u"Reprendre"_s));
        screens.press(Qt::Key_Down);
        QVERIFY(isOn(u"Brume"_s));
        screens.press(Qt::Key_Up);
        screens.press(Qt::Key_Up);
        screens.press(Qt::Key_Down);
        QVERIFY(isOn(u"Reprendre"_s));

        // A page without anything featured starts on its first row.
        screens.press(Qt::Key_Down);
        screens.click(u"Films"_s);
        QTRY_VERIFY(!screens.showing(u"Les Passeurs"_s) && screens.showing(u"Brume"_s));
        QTRY_VERIFY(isOn(u"Brume"_s));
    }

    void back_from_the_player_the_page_stays_where_the_wheel_left_it()
    {
        Library server;
        QJsonArray recent{added(u"movie-3"_s, u"Écume"_s)};
        server.others["/home"] =
            home({started(first, u"Brume"_s, 40, 60, 20)},
                 {started(second, u"Marée"_s, 0, 60, 4)}, recent,
                 {featured(u"tv-1"_s, u"Les Passeurs"_s, {})});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Brume"_s));
        auto *view = screens.window->findChild<QQuickItem *>(u"view"_s);
        QTRY_VERIFY(screens.window->activeFocusItem()->property("text").toString()
                    == u"Détails"_s);
        screens.press(Qt::Key_Down);
        QVERIFY(screens.window->findChild<QQuickItem *>(u"resume"_s)->hasFocus());
        QTest::qWait(300);
        // As the wheel does, without its glide.
        view->setProperty("contentY", 500);
        screens.click(u"Marée"_s);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        screens.press(Qt::Key_Escape);
        QVERIFY(screens.showing(u"Marée"_s));
        QTest::qWait(300);
        QCOMPARE(view->property("contentY").toDouble(), 500.0);
    }

    void a_row_that_goes_away_gives_the_keyboard_to_the_next()
    {
        Library server;
        const QJsonObject tide = started(second, u"Marée"_s, 0, 60, 4);
        server.others["/home"] = home({started(first, u"Brume"_s, 40, 60, 20)}, {tide});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Brume"_s));
        auto *next = screens.window->findChild<QQuickItem *>(u"next"_s);
        QTRY_VERIFY(screens.window->findChild<QQuickItem *>(u"resume"_s)->hasFocus());
        server.others["/home"] = home({}, {tide});
        QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
        QTRY_VERIFY(!screens.showing(u"Brume"_s));
        QTRY_VERIFY(next->hasFocus());
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QCOMPARE(screens.player->files(), QStringList{u"Sombre"_s});
    }

    void a_featured_work_with_nothing_to_play_leaves_the_keyboard_on_its_details()
    {
        Library server;
        const QJsonObject resume{{u"video"_s, first}, {u"season"_s, {}}, {u"episode"_s, {}},
                                 {u"position"_s, 40}};
        server.others["/home"] = home({}, {}, {},
                                      {featured(u"movie-1"_s, u"Écume"_s, resume),
                                       featured(u"movie-2"_s, u"Grève"_s, {})});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        QTRY_VERIFY(screens.window->activeFocusItem()->property("text").toString()
                    == u"Reprendre"_s);
        const auto isOn = [&](const QString &text) {
            return screens.window->activeFocusItem()->property("text").toString() == text;
        };
        // By the button beside, then to the next work.
        screens.press(Qt::Key_Right);
        QVERIFY(isOn(u"Détails"_s));
        screens.press(Qt::Key_Left);
        QVERIFY(isOn(u"Reprendre"_s));
        screens.press(Qt::Key_Right);
        screens.press(Qt::Key_Right);
        QVERIFY(screens.showing(u"Grève"_s));
        QVERIFY(isOn(u"Détails"_s));
        screens.press(Qt::Key_Left);
        QVERIFY(screens.showing(u"Écume"_s));
        QVERIFY(isOn(u"Reprendre"_s));
        screens.press(Qt::Key_Right);
        screens.press(Qt::Key_Right);
        server.others["/works/movie-2"] = whole(featured(u"movie-2"_s, u"Grève"_s, {}));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"Ada Brisant"_s));
        // Nothing to play: the keyboard is on what there is.
        QVERIFY(!screens.showing(u"resume"_s));
        QTRY_VERIFY(screens.showing(u"cast"_s)->hasFocus());
    }

    void before_the_list_is_read_a_card_played_again_starts_where_its_page_says()
    {
        Library server;
        server.others["/home?category=films"] = home({started(first, u"Brume"_s, 40, 60)});
        server.silent = true;
        const Screens screens;
        QTRY_COMPARE(server.requests.value(0), "GET /videos HTTP/1.1"_ba);
        server.silent = false;
        screens.click(u"Films"_s);
        QTRY_VERIFY(screens.showing(u"Brume"_s));
        for (int i = 0; i < 2; ++i) {
            screens.click(u"Brume"_s);
            QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
            QVERIFY(screens.player->position() >= 34);
            // Left at once: under the time that is told.
            screens.player->seek(0);
            QTRY_VERIFY_WITH_TIMEOUT(screens.player->position() < 20, patience);
            server.silent = true;
            screens.press(Qt::Key_Escape);
            server.silent = false;
        }
    }

    void each_tab_asks_for_its_category()
    {
        Library server;
        server.others["/home"] = home({}, {}, {added(u"movie-1"_s, u"Écume"_s)});
        server.others["/home?category=films"] = home({}, {}, {added(u"movie-2"_s, u"Dunes"_s)});
        server.others["/home?category=series"] = home();
        server.others["/home?category=animes"] = home();
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        screens.click(u"Films"_s);
        QTRY_VERIFY(screens.showing(u"Dunes"_s));
        QVERIFY(!screens.showing(u"Écume"_s));
        // With the keyboard from there, back to the first.
        screens.press(Qt::Key_Up);
        for (const QString &none : {u"Aucune série"_s, u"Aucun animé"_s}) {
            screens.press(Qt::Key_Right);
            screens.press(Qt::Key_Return);
            QTRY_VERIFY2(screens.showing(none), qPrintable(none));
        }
        for (int i = 0; i < 3; ++i)
            screens.press(Qt::Key_Left);
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"Écume"_s));
    }

    void a_category_shows_all_its_works_as_asked_of_the_server()
    {
        Library server;
        server.others["/home?category=films"] = home({}, {}, {added(u"movie-9"_s, u"Écume"_s)});
        server.others["/works?category=films&sort=title"] = works({1, 2, 3});
        server.others["/works/filters?category=films"] =
            R"({"genres":["Drame","Science-fiction & Fantastique"],"years":[2021,1998]})";
        server.others["/works?category=films&genre=Science-fiction%20%26%20Fantastique&sort=title"] =
            works({3});
        const QByteArray narrowed =
            "/works?category=films&genre=Science-fiction%20%26%20Fantastique&year=1998";
        server.others[narrowed + "&sort=title"] = works({});
        server.others[narrowed + "&unseen=true&sort=title"] = works({});
        server.others[narrowed + "&unseen=true&sort=added"] = works({2, 1});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Aucun titre reconnu"_s));
        QVERIFY(!screens.showing(u"Tous les films"_s));
        screens.click(u"Films"_s);
        QTRY_VERIFY(screens.showing(u"Film 3"_s));
        for (const QString &text : {u"Tous les films"_s, u"Genre"_s, u"Année"_s,
                                    u"Pas encore vus"_s, u"Trier : A → Z"_s, u"Vu"_s})
            QVERIFY2(screens.showing(text), qPrintable(text));
        const QQuickItem *card = screens.showing(u"Film 2"_s);
        while (card && !card->property("seen").isValid())
            card = card->parentItem();
        QVERIFY(card && card->property("seen").toBool());

        const auto choose = [&](const QString &pill, const QString &line) {
            QTRY_VERIFY(screens.showing(pill));
            screens.view()->setProperty("contentY", screens.end());
            screens.click(pill);
            QVERIFY(screens.showing(u"menu"_s));
            screens.click(line);
            QVERIFY(!screens.showing(u"menu"_s));
        };
        choose(u"genre"_s, u"Science-fiction"_s);
        QTRY_VERIFY(!screens.showing(u"Film 1"_s));
        QVERIFY(screens.showing(u"Film 3"_s));
        choose(u"year"_s, u"1998"_s);
        QTRY_VERIFY(screens.showing(u"Aucun titre ne correspond à ces filtres"_s));
        QVERIFY(!screens.showing(u"Réessayer"_s));
        // The filters stay to be changed, and say what they are.
        QCOMPARE(screens.showing(u"year"_s)->property("text").toString(), u"1998"_s);
        const qsizetype asked = server.requests.size();
        QTRY_VERIFY(screens.showing(u"unseen"_s));
        screens.click(u"unseen"_s);
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Return);
        QTRY_COMPARE(server.requests.size(), asked + 1);
        QCOMPARE(server.requests.last(),
                 "GET " + narrowed + "&unseen=true&sort=title HTTP/1.1");
        QTRY_VERIFY(screens.showing(u"Aucun titre ne correspond"_s));
        choose(u"sort"_s, u"Ajout récent"_s);
        QTRY_VERIFY(screens.showing(u"Film 2"_s));
        QVERIFY(screens.showing(u"Trier : Ajout récent"_s));
        // In the order of the server.
        screens.window->grabWindow();
        QVERIFY(screens.showing(u"Film 2"_s)->mapToScene({}).x()
                < screens.showing(u"Film 1"_s)->mapToScene({}).x());

        // Another tab starts anew.
        server.others["/home?category=series"] = home({}, {}, {added(u"tv-9"_s, u"Marée"_s)});
        server.others["/works?category=series&sort=title"] = works({4});
        screens.click(u"Séries"_s);
        QTRY_VERIFY(screens.showing(u"Film 4"_s));
        QVERIFY(screens.showing(u"Toutes les séries"_s));
        QVERIFY(screens.showing(u"Trier : A → Z"_s));
    }

    void a_menu_is_for_the_keyboard_too_and_closes_without_choosing()
    {
        Library server;
        server.others["/home?category=films"] = home({}, {}, {added(u"movie-9"_s, u"Écume"_s)});
        server.others["/works?category=films&sort=title"] = works({1, 2});
        QJsonArray years;
        for (int year = 2026; year > 1960; --year)
            years.append(year);
        server.others["/works/filters?category=films"] =
            QJsonDocument(QJsonObject{{u"genres"_s, QJsonArray{u"Drame"_s}}, {u"years"_s, years}})
                .toJson();
        server.others["/works?category=films&year=2025&sort=title"] = works({2});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Aucun titre reconnu"_s));
        screens.click(u"Films"_s);
        QTRY_VERIFY(screens.showing(u"Film 2"_s));
        screens.press(Qt::Key_Up);
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Down);
        const auto isOn = [&](const QString &name) {
            return screens.window->activeFocusItem()->objectName() == name;
        };
        QVERIFY(isOn(u"genre"_s));
        screens.press(Qt::Key_Right);
        QVERIFY(isOn(u"year"_s));
        QTest::qWait(300);

        const qsizetype asked = server.requests.size();
        // As long as the window lets it be, and the window ends after it.
        screens.press(Qt::Key_Return);
        const QQuickItem *lines = screens.showing(u"lines"_s);
        QVERIFY(lines);
        QVERIFY(lines->mapToScene({}).y() >= 0);
        QVERIFY(lines->mapToScene({0, lines->height()}).y() <= 720);
        screens.press(Qt::Key_Escape);
        QVERIFY(!screens.showing(u"menu"_s));
        QVERIFY(isOn(u"year"_s));
        // Still the same page.
        QVERIFY(screens.showing(u"Tous les films"_s));
        for (const Qt::Key key : {Qt::Key_Tab, Qt::Key_Backtab, Qt::Key_Return}) {
            screens.press(Qt::Key_Space);
            QVERIFY(screens.showing(u"menu"_s));
            screens.press(key);
            QVERIFY(!screens.showing(u"menu"_s));
            QVERIFY(isOn(u"year"_s));
        }
        // Outside, be it on a tab.
        screens.press(Qt::Key_Space);
        QTest::mouseClick(screens.window, Qt::LeftButton, {},
                          screens.showing(u"search"_s)->mapToScene({22, 22}).toPoint());
        QVERIFY(!screens.showing(u"menu"_s));
        QVERIFY(screens.showing(u"Tous les films"_s));
        // A window of another size would leave it away from its pill.
        screens.press(Qt::Key_Space);
        screens.window->resize(980, 700);
        QTRY_VERIFY(!screens.showing(u"menu"_s));
        QCOMPARE(server.requests.size(), asked);

        screens.press(Qt::Key_Space);
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(!screens.showing(u"Film 1"_s));
        QCOMPARE(server.requests.last(), "GET /works?category=films&year=2025&sort=title HTTP/1.1");
        QVERIFY(isOn(u"year"_s));
    }

    void thousands_of_works_are_only_built_in_sight_and_keep_their_place()
    {
        Library server;
        const QJsonArray recent{added(u"movie-9"_s, u"Écume"_s)};
        server.others["/home?category=films"] = home({}, {}, recent);
        server.others["/works?category=films&sort=title"] = works(upTo(5000));
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Aucun titre reconnu"_s));
        screens.click(u"Films"_s);
        QTRY_VERIFY(screens.showing(u"Film 1"_s));
        QQuickItem *grid = screens.showing(u"grid"_s);
        QVERIFY(grid);
        const auto built = [&] {
            return grid->property("contentItem").value<QQuickItem *>()->childItems().size();
        };
        QVERIFY(built() < 60);
        // Anywhere in the page, the window is full of cards.
        QTRY_VERIFY(screens.end() > 100000);
        const double end = screens.end();
        for (const double place : {end / 3, end, end / 2}) {
            screens.view()->setProperty("contentY", place);
            screens.window->grabWindow();
            QVERIFY(built() < 60);
            QCOMPARE(grid->property("contentY").toDouble(), grid->y());
            QVERIFY(std::abs(grid->mapToScene({}).y()) < 1 || place == end);
        }
        screens.view()->setProperty("contentY", end);
        QVERIFY(screens.showing(u"Film 5000"_s));
        screens.view()->setProperty("contentY", end / 2);

        // Read again, with a row more above and a work less: what is looked at does not move.
        screens.window->grabWindow();
        const auto seenAt = [&](double y) {
            const QQuickItem *cards = grid->property("contentItem").value<QQuickItem *>();
            const QPointF at = cards->mapFromScene(QPointF(100, y));
            const QQuickItem *card = cards->childAt(at.x(), at.y());
            return card ? card->property("title").toString() : QString();
        };
        const QString title = seenAt(300);
        QVERIFY(title.startsWith(u"Film "_s));
        const double top = screens.showing(title)->mapToScene({}).y();
        server.others["/home?category=films"] = home({started(first, u"Brume"_s, 40, 60)}, {}, recent);
        server.others["/works?category=films&sort=title"] = works(upTo(4999));
        QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
        QTRY_COMPARE(grid->property("count").toInt(), 4999);
        QTRY_VERIFY(screens.showing(u"Brume"_s));
        screens.window->grabWindow();
        QCOMPARE(seenAt(300), title);
        QCOMPARE(screens.showing(title)->mapToScene({}).y(), top);
    }

    void the_grid_goes_from_card_to_card_and_opens_them()
    {
        Library server;
        server.others["/home?category=films"] =
            home({started(first, u"Brume"_s, 40, 60)}, {}, {added(u"movie-9"_s, u"Écume"_s)});
        server.others["/works?category=films&sort=title"] = works(upTo(400));
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Aucun titre reconnu"_s));
        screens.click(u"Films"_s);
        QTRY_VERIFY(screens.showing(u"Film 1"_s));
        QQuickItem *grid = screens.showing(u"grid"_s);
        QSignalSpy opened(screens.page(), SIGNAL(open(QString)));
        const auto isOn = [&](const QString &title) {
            const QQuickItem *card = screens.window->activeFocusItem();
            return card->property("title").toString() == title && card->mapToScene({}).y() >= 80
                && card->mapToScene({0, card->height()}).y() <= 720;
        };
        QTRY_VERIFY(isOn(u"Brume"_s));
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Return);
        QCOMPARE(opened.takeFirst(), QVariantList{u"movie-9"_s});
        screens.press(Qt::Key_Escape);
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Down);
        QTRY_VERIFY(isOn(u"Film 1"_s));
        // Four to a line in this window.
        for (int i = 0; i < 3; ++i)
            screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Right);
        QTRY_VERIFY(isOn(u"Film 14"_s));
        screens.press(Qt::Key_Return);
        QCOMPARE(opened.takeFirst(), QVariantList{u"movie-14"_s});
        screens.press(Qt::Key_Escape);

        // A video played from above and left: the keyboard and the page are where they were.
        QTest::qWait(300);
        const double place = screens.view()->property("contentY").toDouble();
        QMetaObject::invokeMethod(screens.page(), "play", Q_ARG(QString, first),
                                  Q_ARG(QString, u"Brume"_s), Q_ARG(double, 40));
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        // The works before the one with the keyboard are fewer.
        QList<int> fewer = upTo(400);
        fewer.removeAt(4);
        server.others["/works?category=films&sort=title"] = works(fewer);
        screens.press(Qt::Key_Escape);
        QTRY_COMPARE(grid->property("count").toInt(), 399);
        QTest::qWait(300);
        QCOMPARE(screens.view()->property("contentY").toDouble(), place);
        QCOMPARE(screens.window->activeFocusItem()->property("title").toString(), u"Film 14"_s);

        // The wheel goes on without the keyboard, which then goes on from there.
        const QPointF over(480, 400);
        for (int i = 0; i < 12; ++i) {
            QWheelEvent wheel(over, screens.window->mapToGlobal(over), {}, {0, -960}, Qt::NoButton,
                              Qt::NoModifier, Qt::NoScrollPhase, false);
            wheel.setTimestamp(1000 + 20 * i);
            QCoreApplication::sendEvent(screens.window, &wheel);
            QTest::qWait(20);
        }
        QTRY_VERIFY(screens.view()->property("contentY").toDouble() > place + 2000);
        QTRY_VERIFY(!screens.view()->property("moving").toBool());
        const double far = screens.view()->property("contentY").toDouble();
        QVERIFY(screens.window->activeFocusItem()->property("title").toString() != u"Film 14"_s);
        screens.press(Qt::Key_Left);
        QTest::qWait(300);
        QVERIFY(std::abs(screens.view()->property("contentY").toDouble() - far) < 400);

        // Out by the top, to the filters.
        screens.click(u"Accueil"_s);
        QTRY_VERIFY(!screens.showing(u"grid"_s));
        screens.click(u"Films"_s);
        QTRY_VERIFY(screens.showing(u"Film 1"_s));
        QTRY_VERIFY(isOn(u"Brume"_s));
        for (int i = 0; i < 3; ++i)
            screens.press(Qt::Key_Down);
        QTRY_VERIFY(isOn(u"Film 1"_s));
        screens.press(Qt::Key_Up);
        QCOMPARE(screens.window->activeFocusItem()->objectName(), u"genre"_s);
        screens.press(Qt::Key_Up);
        QTRY_VERIFY(isOn(u"Écume"_s));
    }

    void enter_on_a_card_out_of_sight_brings_it_back_and_does_nothing_else()
    {
        Library server;
        server.others["/home"] = home({started(first, u"Brume"_s, 40, 60, 20)},
                                      {started(second, u"Marée"_s, 0, 60, 4)},
                                      {added(u"movie-9"_s, u"Écume"_s)});
        server.others["/home?category=films"] = home({}, {}, {added(u"movie-9"_s, u"Écume"_s)});
        server.others["/works?category=films&sort=title"] = works(upTo(40));
        server.others["/works/movie-9"] = whole(featured(u"movie-9"_s, u"Écume"_s, {}));
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Brume"_s));
        const auto inSight = [&] {
            const QQuickItem *card = screens.window->activeFocusItem();
            return card->mapToScene({}).y() >= 80
                && card->mapToScene({0, card->height()}).y() <= 720;
        };
        // A row of the home page, run over by the page once it stands still.
        QTest::qWait(300);
        screens.view()->setProperty("contentY", screens.end());
        QVERIFY(!inSight());
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(inSight());
        QCOMPARE(screens.player->files(), QStringList());
        QVERIFY(screens.showing(u"Brume"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QCOMPARE(screens.player->files(), QStringList{u"<b>Clair</b>"_s});
        screens.press(Qt::Key_Escape);

        // The grid of a category, left under the window.
        screens.click(u"Films"_s);
        QTRY_VERIFY(screens.showing(u"Film 1"_s));
        // Both answers of the page, and the keyboard on its first row, before it is moved.
        QTRY_COMPARE(screens.window->activeFocusItem()->property("title").toString(), u"Écume"_s);
        QSignalSpy opened(screens.page(), SIGNAL(open(QString)));
        for (int i = 0; i < 2; ++i)
            screens.press(Qt::Key_Down);
        QCOMPARE(screens.window->activeFocusItem()->property("title").toString(), u"Film 1"_s);
        QTest::qWait(300);
        screens.view()->setProperty("contentY", 0);
        QVERIFY(!inSight());
        screens.press(Qt::Key_Space);
        QTRY_VERIFY(inSight());
        QCOMPARE(opened.size(), 0);
        screens.press(Qt::Key_Space);
        QCOMPARE(opened.takeFirst(), QVariantList{u"movie-1"_s});
    }

    void works_that_cannot_be_read_are_asked_again()
    {
        Library server;
        server.others["/home?category=films"] = home({}, {}, {added(u"movie-9"_s, u"Écume"_s)});
        server.others["/works?category=films&sort=title"] = "{}";
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Aucun titre reconnu"_s));
        screens.click(u"Films"_s);
        QTRY_VERIFY(screens.showing(u"La réponse du serveur est illisible."_s));
        server.others["/works?category=films&sort=title"] = works({1, 2});
        screens.press(Qt::Key_Up);
        for (int i = 0; i < 3; ++i)
            screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"Film 1"_s));
        QVERIFY(!screens.showing(u"Réessayer"_s));
        QCOMPARE(screens.window->activeFocusItem()->objectName(), u"genre"_s);

        // The cards of another order are not passed off as those asked for.
        screens.press(Qt::Key_Left);
        screens.click(u"sort"_s);
        screens.click(u"Année de sortie"_s);
        QTRY_VERIFY(screens.showing(u"illisible"_s));
        QVERIFY(!screens.showing(u"Film 1"_s));
        // But those already there stay when they only could not be read again.
        // Nor are they back while these are asked again.
        server.silent = true;
        screens.click(u"Réessayer"_s);
        QTRY_COMPARE(server.held.size(), 1);
        QVERIFY(!screens.showing(u"Film 1"_s));
        QVERIFY(screens.showing(loading));
        screens.press(Qt::Key_Down);
        QCOMPARE(screens.window->activeFocusItem()->objectName(), u"sort"_s);
        server.silent = false;
        server.held.first()->write(httpResponse(works({1})));
        QTRY_VERIFY(screens.showing(u"Film 1"_s) && !screens.showing(u"Film 2"_s));
        server.others["/works?category=films&sort=year"] = "{}";
        const qsizetype asked = server.requests.size();
        QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
        QTRY_VERIFY(server.requests.size() >= asked + 4);
        QTest::qWait(200);
        QVERIFY(screens.showing(u"Film 1"_s));
        // The last card goes: the keyboard goes to the filters.
        screens.press(Qt::Key_Down);
        QCOMPARE(screens.window->activeFocusItem()->property("title").toString(), u"Film 1"_s);
        server.others["/works?category=films&sort=year"] = works({});
        QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
        QTRY_VERIFY(!screens.showing(u"Film 1"_s));
        QTRY_VERIFY(screens.window->activeFocusItem()->objectName() != QString()
                    && screens.showing(screens.window->activeFocusItem()->objectName()));
    }

    void a_category_without_rows_says_one_thing_at_a_time()
    {
        Library server;
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Aucun titre reconnu"_s));
        screens.window->resize(960, 540);
        const auto said = [&](const QString &text) {
            const QList<QQuickItem *> items = screens.window->findChildren<QQuickItem *>();
            return std::count_if(items.begin(), items.end(), [&](const QQuickItem *item) {
                return item->isVisible() && item->inherits("QQuickText")
                    && item->property("text").toString().contains(text);
            });
        };
        screens.click(u"Films"_s);
        QCOMPARE(said(loading), 1);
        QTRY_VERIFY(screens.showing(u"Aucun film"_s));
        QTest::qWait(200);
        QCOMPARE(said(u"Aucun"_s), 1);
        QVERIFY(!screens.showing(u"Tous les films"_s));
        server.refusal = httpResponse({}, "500 Internal Server Error");
        screens.click(u"Séries"_s);
        QTRY_VERIFY(screens.showing(u"Réessayer"_s));
        QTest::qWait(200);
        QCOMPARE(said(u"Réessayer"_s), 1);
        QVERIFY(!screens.showing(u"Toutes les séries"_s));
    }

    void read_again_under_another_page_the_home_page_keeps_its_keyboard()
    {
        Library server;
        const QJsonArray works{featured(u"tv-1"_s, u"Les Passeurs"_s, {})};
        const QJsonObject mist = started(first, u"Brume"_s, 40, 60, 20);
        const QJsonObject tide = started(second, u"Marée"_s, 0, 60, 4);
        const QJsonArray recent{added(u"movie-3"_s, u"Écume"_s)};
        server.others["/home"] = home({mist}, {tide}, recent, works);
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Brume"_s));
        const auto *resume = screens.window->findChild<QQuickItem *>(u"resume"_s);
        const auto *next = screens.window->findChild<QQuickItem *>(u"next"_s);
        QTRY_VERIFY(screens.window->activeFocusItem()->property("text").toString()
                    == u"Détails"_s);
        for (int i = 0; i < 2; ++i)
            screens.press(Qt::Key_Down);
        QVERIFY(next->hasFocus());
        QTest::qWait(300);
        const double place = screens.view()->property("contentY").toDouble();
        QVERIFY(place > 0);
        const auto again = [&] {
            const qsizetype asked = server.requests.size();
            QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
            QTRY_VERIFY(server.requests.size() >= asked + 2);
            QTest::qWait(200);
        };
        screens.click(u"search"_s);
        server.others["/home"] = home({mist}, {tide, mist}, recent, works);
        again();
        screens.press(Qt::Key_Escape);
        QVERIFY(next->hasActiveFocus());
        QTest::qWait(300);
        QCOMPARE(screens.view()->property("contentY").toDouble(), place);

        // And gives it to the next row when its own went away meanwhile.
        screens.click(u"search"_s);
        server.others["/home"] = home({mist}, {}, recent, works);
        again();
        screens.press(Qt::Key_Escape);
        QTRY_VERIFY(screens.window->findChild<QQuickItem *>(u"recent"_s)->hasActiveFocus());
        QVERIFY(!resume->hasFocus());
    }

    void what_comes_above_or_under_what_is_looked_at_does_not_move_it()
    {
        Library server;
        const QJsonArray recent{added(u"movie-9"_s, u"Écume"_s)};
        const QJsonObject mist = started(first, u"Brume"_s, 40, 60);
        const QJsonObject tide = started(second, u"Marée"_s, 0, 60, 4);
        const QJsonArray works{featured(u"movie-9"_s, u"Grève"_s, {})};
        server.others["/home?category=films"] = home({mist}, {}, {}, works);
        server.others["/works?category=films&sort=title"] = ::works(upTo(400));
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Aucun titre reconnu"_s));
        screens.click(u"Films"_s);
        QTRY_VERIFY(screens.showing(u"Film 1"_s));
        screens.window->grabWindow();
        QTest::qWait(300);
        const auto again = [&] {
            QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
        };
        // A row under the one looked at.
        screens.view()->setProperty("contentY", 150);
        const double at = screens.showing(u"Brume"_s)->mapToScene({}).y();
        server.others["/home?category=films"] = home({mist}, {tide}, recent, works);
        again();
        QTRY_VERIFY(screens.showing(u"Marée"_s));
        QTest::qWait(200);
        QCOMPARE(screens.showing(u"Brume"_s)->mapToScene({}).y(), at);

        // The featured works go, and come back, over the grid.
        screens.view()->setProperty("contentY", 4000);
        screens.window->grabWindow();
        const QString seen = u"Film 30"_s;
        QVERIFY(screens.showing(seen));
        const double there = screens.showing(seen)->mapToScene({}).y();
        for (const QJsonArray &above : {QJsonArray(), works}) {
            server.others["/home?category=films"] = home({mist}, {tide}, recent, above);
            again();
            QTRY_COMPARE(screens.page()->property("answer").toMap()[u"featured"_s].toList().size(),
                         above.size());
            QTest::qWait(200);
            screens.window->grabWindow();
            QCOMPARE(screens.showing(seen)->mapToScene({}).y(), there);
        }
    }

    void down_from_past_the_end_of_the_last_line_goes_to_the_last_card()
    {
        Library server;
        server.others["/home?category=films"] = home({}, {}, {added(u"movie-9"_s, u"Écume"_s)});
        server.others["/works?category=films&sort=title"] = works(upTo(6));
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Aucun titre reconnu"_s));
        screens.click(u"Films"_s);
        QTRY_VERIFY(screens.showing(u"Film 6"_s));
        for (int i = 0; i < 2; ++i)
            screens.press(Qt::Key_Down);
        for (int i = 0; i < 3; ++i)
            screens.press(Qt::Key_Right);
        const auto isOn = [&](const QString &title) {
            return screens.window->activeFocusItem()->property("title").toString() == title;
        };
        QVERIFY(isOn(u"Film 4"_s));
        for (int i = 0; i < 2; ++i) {
            screens.press(Qt::Key_Down);
            QVERIFY(isOn(u"Film 6"_s));
        }
    }

    void the_button_of_the_grid_gives_the_keyboard_back_once_hidden()
    {
        Library server;
        server.others["/home?category=films"] = home({}, {}, {added(u"movie-9"_s, u"Écume"_s)});
        server.others["/works?category=films&sort=title"] = "{}";
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Aucun titre reconnu"_s));
        screens.click(u"Films"_s);
        QTRY_VERIFY(screens.showing(u"Réessayer"_s));
        for (int i = 0; i < 2; ++i)
            screens.press(Qt::Key_Down);
        QCOMPARE(screens.window->activeFocusItem()->property("text").toString(), u"Réessayer"_s);
        // Read again without it.
        server.others["/works?category=films&sort=title"] = works({1, 2});
        QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
        QTRY_VERIFY(screens.showing(u"Film 1"_s));
        QCOMPARE(screens.window->activeFocusItem()->objectName(), u"genre"_s);
    }

    void a_film_has_its_page()
    {
        Library server;
        server.others["/home"] = home({}, {}, {added(u"movie-3"_s, u"Écume"_s)});
        const QJsonObject film = featured(u"movie-3"_s, u"<b>Écume</b>"_s,
                                          QJsonObject{{u"video"_s, second}, {u"season"_s, {}},
                                                      {u"episode"_s, {}}, {u"position"_s, 40}});
        server.others["/works/movie-3"] = whole(film, {{u"runtime"_s, 166}, {u"video"_s, second},
                                                       {u"progress"_s, left(40, 9000)}, {u"seen"_s, false}, {u"endYear"_s, {}}});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        screens.click(u"2021"_s);
        QVERIFY(screens.showing(loading));
        QTRY_VERIFY(screens.showing(u"<b>Écume</b>"_s));
        QVERIFY(!screens.showing(loading));
        for (const QString &text :
             {u"2005   ·   2 h 46   ·   ★ 8,3   ·   12+   ·   Drame, Mystère"_s, u"Reprendre"_s,
              u"2 h 30"_s, u"Une ville sous la brume."_s, u"Réalisation   Lise Ormeau"_s,
              u"Distribution"_s, u"Ada Brisant"_s, u"La gardienne"_s})
            QVERIFY2(screens.showing(text), qPrintable(text));
        QVERIFY(screens.showing(u"progress"_s));
        // The words end before the cast begins.
        screens.window->grabWindow();
        QVERIFY(screens.showing(u"credits"_s)->mapToScene({0, 18}).y()
                < screens.showing(u"cast"_s)->mapToScene({}).y());

        // By the keyboard, to the cast and back.
        QTRY_VERIFY(screens.showing(u"resume"_s)->hasActiveFocus());
        screens.press(Qt::Key_Down);
        QVERIFY(screens.showing(u"cast"_s)->hasActiveFocus());
        QTRY_VERIFY(screens.showing(u"Ada Brisant"_s)->mapToScene({0, 20}).y() <= 720);
        screens.press(Qt::Key_Right);
        QCOMPARE(screens.window->activeFocusItem()->property("label").toString(), u"Élie Marnier"_s);
        screens.press(Qt::Key_Up);
        QTRY_COMPARE(screens.showing(u"work"_s)->property("contentY").toDouble(), 0.0);
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QCOMPARE(screens.player->files(), QStringList{u"Sombre"_s});
        QVERIFY(screens.player->position() >= 34);

        // Seen meanwhile: the page says so, and is left by Escape.
        QJsonObject seen = film;
        seen[u"resume"_s] = QJsonObject{{u"video"_s, second}, {u"season"_s, {}},
                                        {u"episode"_s, {}}, {u"position"_s, 0}};
        server.others["/works/movie-3"] = whole(seen, {{u"runtime"_s, 166}, {u"progress"_s, {}}});
        screens.press(Qt::Key_Escape);
        QTRY_VERIFY(screens.showing(u"Lecture"_s));
        QVERIFY(!screens.showing(u"progress"_s));
        QVERIFY(screens.showing(u"resume"_s)->hasActiveFocus());
        screens.press(Qt::Key_Escape);
        QVERIFY(screens.showing(u"Ajouts récents"_s));
        QVERIFY(screens.window->findChild<QQuickItem *>(u"recent"_s)->hasFocus());
    }

    void a_film_with_a_long_overview_and_no_date_keeps_its_rows_apart()
    {
        Library server;
        server.others["/home"] = home({}, {}, {added(u"movie-3"_s, u"Écume"_s)});
        server.others["/works/movie-3"] =
            whole(featured(u"movie-3"_s, u"Un titre qui n’en finit pas de s’allonger "_s.repeated(5), {}),
                  {{u"year"_s, {}}, {u"endYear"_s, {}}, {u"rating"_s, {}}, {u"certification"_s, {}},
                   {u"genres"_s, QJsonArray()}, {u"overview"_s, u"La marée monte. "_s.repeated(70)}});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        screens.click(u"2021"_s);
        QTRY_VERIFY(screens.showing(u"Ada Brisant"_s));
        screens.window->grabWindow();
        QCOMPARE(screens.showing(u"facts"_s)->property("text").toString(), QString());
        const QQuickItem *overview = screens.showing(u"La marée monte."_s);
        QVERIFY(overview->height() > 200);
        const QQuickItem *credits = screens.showing(u"credits"_s);
        QVERIFY(overview->mapToScene({0, overview->height()}).y() < credits->mapToScene({}).y());
        QVERIFY(credits->mapToScene({0, credits->height()}).y()
                < screens.showing(u"Distribution"_s)->mapToScene({}).y());
    }

    void a_page_of_a_work_that_cannot_be_read_says_why_and_is_asked_again()
    {
        Library server;
        server.others["/home"] = home({}, {}, {added(u"movie-3"_s, u"Écume"_s)});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        server.others["/works/movie-3"] = "non";
        screens.click(u"2021"_s);
        QTRY_VERIFY(screens.showing(u"La réponse du serveur est illisible."_s));
        server.others["/works/movie-3"] = whole(featured(u"movie-3"_s, u"Écume"_s, {}));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"Ada Brisant"_s));
        QVERIFY(!screens.showing(u"Réessayer"_s));
        // A tab leaves it.
        screens.click(u"Films"_s);
        QVERIFY(!screens.showing(u"Ada Brisant"_s));
    }

    void a_series_opens_on_the_season_to_go_on_with()
    {
        Library server;
        const QJsonObject series =
            featured(u"tv-1"_s, u"Les Passeurs"_s,
                     QJsonObject{{u"video"_s, first}, {u"season"_s, 2}, {u"episode"_s, 2},
                                 {u"position"_s, 31}});
        server.others["/home"] = home({}, {}, {}, {series});
        const QJsonArray seasons{
            season(0, u"Hors-série"_s, {episode(1, u"Le carnet"_s, {})}, false),
            season(1, {}, {episode(1, u"L’embarcadère"_s, {})}, false),
            season(2, {}, {episode(1, u"<i>La brume</i>"_s, second, {}, true),
                           episode(2, u"La crue"_s, first, left(31, 1651)),
                           episode(3, {}, second), episode(4, u"Le gué"_s, {})}, true, 1)};
        server.others["/works/tv-1"] = whole(series, {{u"seasons"_s, seasons}});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Les Passeurs"_s));
        screens.click(u"Détails"_s);
        QTRY_VERIFY(screens.showing(u"1. <i>La brume</i>"_s));
        for (const QString &text :
             {u"2005 – 2020   ·   ★ 8,3   ·   12+   ·   Créée par Lise Ormeau"_s,
              u"Reprendre S2 · É2"_s, u"Saison 2"_s, u"4 épisodes · 1 vu"_s, u"28 sept. 2006"_s,
              u"Le phare s’éteint."_s, u"Vu"_s, u"2. La crue"_s, u"27 min"_s, u"Épisode 3"_s,
              u"42 min"_s, u"4. Le gué"_s, u"Pas téléchargé"_s})
            QVERIFY2(screens.showing(text), qPrintable(text));
        // Of a series, the episode has the line.
        const auto card = [&](const QString &title) {
            QQuickItem *item = screens.showing(title);
            while (!item->property("absent").isValid())
                item = item->parentItem();
            return item;
        };
        screens.window->grabWindow();
        QCOMPARE(card(u"1. "_s)->property("progress").toDouble(), 0.0);
        QVERIFY(card(u"2. La crue"_s)->property("progress").toDouble() > 0);
        QVERIFY(card(u"1. "_s)->property("seen").toBool());
        // Three to a line.
        QCOMPARE(card(u"Épisode 3"_s)->y(), card(u"1. "_s)->y());
        QVERIFY(card(u"4. Le gué"_s)->y() > card(u"1. "_s)->y());

        // What is not on the disk does nothing, by the pointer or the keyboard.
        QQuickItem *page = screens.showing(u"work"_s);
        page->setProperty("contentY", 600);
        screens.click(u"4. Le gué"_s);
        QCOMPARE(screens.player->files(), QStringList());

        // Another season, without leaving the place of the menu.
        page->setProperty("contentY", 300);
        const double menu = screens.showing(u"season"_s)->mapToScene({}).y();
        screens.click(u"season"_s);
        for (const QString &text : {u"Hors-série"_s, u"Saison 1"_s, u"pas téléchargée"_s, u"4 épisodes"_s})
            QVERIFY2(screens.showing(text), qPrintable(text));
        screens.click(u"Hors-série"_s);
        QVERIFY(screens.showing(u"1. Le carnet"_s));
        QVERIFY(screens.showing(u"1 épisode · aucun téléchargé"_s));
        QCOMPARE(screens.showing(u"season"_s)->mapToScene({}).y(), menu);

        // The other tab.
        screens.click(u"À propos"_s);
        QVERIFY(!screens.showing(u"1. Le carnet"_s));
        QVERIFY(!screens.showing(u"season"_s));
        for (const QString &text : {u"Résumé"_s, u"Création"_s, u"Années"_s, u"Genres"_s, u"Ada Brisant"_s})
            QVERIFY2(screens.showing(text), qPrintable(text));
        const qsizetype asked = server.requests.size();
        QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
        QTRY_VERIFY(server.requests.size() >= asked + 3);
        QTest::qWait(200);
        QVERIFY(screens.showing(u"Résumé"_s));
        screens.press(Qt::Key_Left);
        QVERIFY(screens.showing(u"1. Le carnet"_s));
        screens.click(u"arrow_back"_s);
        QVERIFY(screens.showing(u"Détails"_s));
    }

    void the_keyboard_goes_through_a_series_and_comes_back_to_the_episode_played()
    {
        Library server;
        QJsonArray episodes;
        for (int i = 1; i <= 200; ++i)
            episodes.append(episode(i, u"Marée"_s, i == 8 ? QJsonValue(second) : QJsonValue()));
        const QJsonObject series =
            featured(u"tv-1"_s, u"Les Passeurs"_s,
                     QJsonObject{{u"video"_s, second}, {u"season"_s, 1}, {u"episode"_s, 8},
                                 {u"position"_s, 0}});
        server.others["/home"] = home({}, {}, {added(u"tv-1"_s, u"Écume"_s)});
        const QJsonObject next = season(2, {}, {episode(1, u"L’estran"_s, first)});
        server.others["/works/tv-1"] =
            whole(series, {{u"seasons"_s, QJsonArray{season(1, {}, episodes), next}}});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        screens.click(u"2021"_s);
        QTRY_VERIFY(screens.showing(u"1. Marée"_s));
        const auto isOn = [&](const QString &name) {
            const QQuickItem *item = screens.window->activeFocusItem();
            return item->objectName() == name || item->property("title").toString() == name;
        };
        QTRY_VERIFY(isOn(u"resume"_s));
        // A whole season, of which only what is in sight is built.
        const QQuickItem *grid = screens.showing(u"episodesGrid"_s);
        QCOMPARE(grid->property("count").toInt(), 200);
        QVERIFY(grid->property("contentItem").value<QQuickItem *>()->childItems().size() < 40);
        for (const QString &name : {u"episodes"_s, u"season"_s, u"1. Marée"_s, u"4. Marée"_s, u"7. Marée"_s}) {
            screens.press(Qt::Key_Down);
            QVERIFY2(isOn(name), qPrintable(name));
        }
        // On what is not on the disk, nothing.
        screens.press(Qt::Key_Return);
        QCOMPARE(screens.player->files(), QStringList());
        screens.press(Qt::Key_Right);
        QTest::qWait(300);
        const QQuickItem *view = screens.showing(u"work"_s);
        const double place = view->property("contentY").toDouble();
        QVERIFY(place > 300);
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QCOMPARE(screens.player->files(), QStringList{u"Sombre"_s});

        // Seen to its end, the next one is of another season: the page does not go there.
        episodes[7] = episode(8, u"Marée"_s, second, {}, true);
        QJsonObject after = series;
        after[u"resume"_s] = QJsonObject{{u"video"_s, first}, {u"season"_s, 2}, {u"episode"_s, 1},
                                         {u"position"_s, 0}};
        server.others["/works/tv-1"] =
            whole(after, {{u"seasons"_s, QJsonArray{season(1, {}, episodes), next}}});
        screens.press(Qt::Key_Escape);
        QTRY_VERIFY(screens.showing(u"Vu"_s));
        QVERIFY(isOn(u"8. Marée"_s));
        QTest::qWait(300);
        QCOMPARE(view->property("contentY").toDouble(), place);

        for (const QString &name : {u"5. Marée"_s, u"2. Marée"_s, u"season"_s, u"episodes"_s}) {
            screens.press(Qt::Key_Up);
            QVERIFY2(isOn(name), qPrintable(name));
        }
        screens.press(Qt::Key_Right);
        QVERIFY(isOn(u"about"_s));
        screens.press(Qt::Key_Down);
        QVERIFY(screens.showing(u"cast"_s)->hasActiveFocus());
        screens.press(Qt::Key_Up);
        screens.press(Qt::Key_Up);
        QVERIFY(isOn(u"resume"_s));
        // Over the page, the header is reached and left.
        screens.press(Qt::Key_Up);
        QVERIFY(!isOn(u"resume"_s));
        screens.press(Qt::Key_Down);
        QVERIFY(isOn(u"resume"_s));
    }

    void read_again_the_featured_works_leave_the_keyboard_on_the_details()
    {
        Library server;
        const QJsonObject resume{{u"video"_s, first}, {u"season"_s, {}}, {u"episode"_s, {}},
                                 {u"position"_s, 40}};
        const QJsonObject film = featured(u"movie-1"_s, u"Écume"_s, resume);
        server.others["/home"] = home({}, {}, {}, {film});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        const auto isOn = [&](const QString &text) {
            return screens.window->activeFocusItem()->property("text").toString() == text;
        };
        QTRY_VERIFY(isOn(u"Reprendre"_s));
        screens.press(Qt::Key_Right);
        QVERIFY(isOn(u"Détails"_s));
        server.others["/home"] =
            home({}, {}, {}, {film, featured(u"movie-2"_s, u"Grève"_s, resume)});
        QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
        QTRY_VERIFY(screens.showing(u"dot1"_s));
        QTest::qWait(200);
        QVERIFY(isOn(u"Détails"_s));
        // Another work starts on its first button.
        screens.press(Qt::Key_Right);
        QVERIFY(screens.showing(u"Grève"_s));
        QVERIFY(isOn(u"Reprendre"_s));
    }

    void a_row_that_appears_above_leaves_the_one_with_the_keyboard_in_sight()
    {
        Library server;
        const QJsonObject mist = started(first, u"Brume"_s, 40, 60, 20);
        const QJsonArray recent{added(u"movie-3"_s, u"Écume"_s)};
        server.others["/home"] = home({mist}, {}, recent);
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Brume"_s));
        const auto *row = screens.window->findChild<QQuickItem *>(u"recent"_s);
        const auto inSight = [&] {
            return row->mapToScene({}).y() >= 80 && row->mapToScene({0, row->height()}).y() <= 720;
        };
        screens.press(Qt::Key_Down);
        QVERIFY(row->hasActiveFocus());
        QTRY_VERIFY(inSight());
        QTest::qWait(300);
        server.others["/home"] = home({mist}, {started(second, u"Marée"_s, 0, 60, 4)}, recent);
        QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
        QTRY_VERIFY(screens.window->findChild<QQuickItem *>(u"next"_s)->isVisible());
        QTest::qWait(400);
        QVERIFY(row->hasActiveFocus());
        QVERIFY(inSight());

        // But one the wheel has left behind does not call the page back.
        screens.view()->setProperty("contentY", 0);
        server.others["/home"] = home({mist}, {}, recent);
        QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
        QTRY_VERIFY(!screens.window->findChild<QQuickItem *>(u"next"_s)->isVisible());
        QTest::qWait(400);
        QCOMPARE(screens.view()->property("contentY").toDouble(), 0.0);
    }

    void a_film_without_a_cast_is_read_to_its_end_by_the_keyboard()
    {
        Library server;
        server.others["/home"] = home({}, {}, {added(u"movie-3"_s, u"Écume"_s)});
        const QJsonObject film = featured(u"movie-3"_s, u"Écume"_s,
                                          QJsonObject{{u"video"_s, second}, {u"season"_s, {}},
                                                      {u"episode"_s, {}}, {u"position"_s, 0}});
        server.others["/works/movie-3"] =
            whole(film, {{u"cast"_s, QJsonArray()}, {u"overview"_s, u"La marée monte. "_s.repeated(70)}});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        screens.window->resize(960, 540);
        screens.click(u"2021"_s);
        QTRY_VERIFY(screens.showing(u"credits"_s));
        QTRY_VERIFY(screens.showing(u"resume"_s)->hasActiveFocus());
        const QQuickItem *credits = screens.showing(u"credits"_s);
        const QQuickItem *view = screens.showing(u"work"_s);
        QVERIFY(credits->mapToScene({}).y() > 540);
        for (int i = 0; i < 6; ++i)
            screens.press(Qt::Key_Down);
        QTRY_VERIFY(credits->mapToScene({0, credits->height()}).y() < 540);
        QVERIFY(screens.showing(u"resume"_s)->hasActiveFocus());
        // Back up, and only then to the header.
        QTest::qWait(300);
        screens.press(Qt::Key_Up);
        QVERIFY(screens.showing(u"resume"_s)->hasActiveFocus());
        for (int i = 0; i < 6; ++i)
            screens.press(Qt::Key_Up);
        QTRY_COMPARE(view->property("contentY").toDouble(), 0.0);
        QVERIFY(!screens.showing(u"resume"_s)->hasActiveFocus());
    }

    void under_the_player_the_rows_of_a_film_stay_where_they_are()
    {
        Library server;
        server.others["/home"] = home({}, {}, {added(u"movie-3"_s, u"Écume"_s)});
        const QJsonObject film = featured(u"movie-3"_s, u"Écume"_s,
                                          QJsonObject{{u"video"_s, second}, {u"season"_s, {}},
                                                      {u"episode"_s, {}}, {u"position"_s, 0}});
        server.others["/works/movie-3"] =
            whole(film, {{u"overview"_s, u"La marée monte. "_s.repeated(70)}});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        screens.click(u"2021"_s);
        QTRY_VERIFY(screens.showing(u"cast"_s));
        screens.window->grabWindow();
        const QQuickItem *cast = screens.showing(u"cast"_s);
        const double place = cast->mapToScene({}).y();
        QTRY_VERIFY(screens.showing(u"resume"_s)->hasActiveFocus());
        screens.press(Qt::Key_Return);
        QVERIFY(!cast->isVisible());
        QCOMPARE(cast->mapToScene({}).y(), place);
    }

    void a_work_that_is_no_longer_in_the_library_leaves_nothing_to_play()
    {
        for (const QString &id : {u"movie-3"_s, u"tv-3"_s}) {
            Library server;
            server.others["/home"] = home({}, {}, {added(id, u"Écume"_s)});
            const QJsonObject work = featured(id, u"Écume"_s,
                                              QJsonObject{{u"video"_s, second}, {u"season"_s, 1},
                                                          {u"episode"_s, 1}, {u"position"_s, 0}});
            const QJsonArray seasons{season(1, {}, {episode(1, u"La crue"_s, second)})};
            server.others["/works/" + id.toUtf8()] = whole(work, {{u"seasons"_s, seasons}});
            const Screens screens;
            QTRY_VERIFY(screens.showing(u"Écume"_s));
            screens.click(u"2021"_s);
            QTRY_VERIFY(screens.showing(u"resume"_s));
            server.refusal = httpResponse({}, "404 Not Found");
            QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
            QTRY_VERIFY(screens.showing(u"Ce titre n’est pas dans la bibliothèque."_s));
            QVERIFY(!screens.showing(u"resume"_s));
            QTest::qWait(200);
            // Back in it, its page is too, and the keyboard.
            server.refusal.clear();
            screens.press(Qt::Key_Return);
            QTRY_VERIFY(screens.showing(u"resume"_s));
            QTRY_VERIFY(screens.showing(u"resume"_s)->hasActiveFocus());
        }
    }

    void a_season_without_episodes_counts_none_in_the_singular()
    {
        Library server;
        server.others["/home"] = home({}, {}, {added(u"tv-3"_s, u"Écume"_s)});
        server.others["/works/tv-3"] = whole(featured(u"tv-3"_s, u"Écume"_s, {}),
                                             {{u"seasons"_s, QJsonArray{season(1, {}, {}, false)}},
                                              {u"openSeason"_s, 1}});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        screens.click(u"2021"_s);
        QTRY_VERIFY(screens.showing(u"count"_s));
        QCOMPARE(screens.showing(u"count"_s)->property("text").toString(),
                 u"0 épisode · aucun téléchargé"_s);
    }

    void with_nothing_to_go_on_with_the_season_shown_is_the_servers_choice()
    {
        Library server;
        server.others["/home"] = home({}, {}, {added(u"tv-3"_s, u"Écume"_s)});
        // What is said of the seasons is the server's too, whatever their episodes are.
        const QJsonArray seasons{season(1, {}, {episode(1, u"Le quai"_s, first)}, false),
                                 season(2, {}, {episode(1, u"Le môle"_s, {})}, true, 7)};
        server.others["/works/tv-3"] =
            whole(featured(u"tv-3"_s, u"Écume"_s, {}),
                  {{u"seasons"_s, seasons}, {u"openSeason"_s, 2}});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        screens.click(u"2021"_s);
        QTRY_VERIFY(screens.showing(u"1. Le môle"_s));
        QCOMPARE(screens.showing(u"count"_s)->property("text").toString(),
                 u"1 épisode · 7 vus"_s);
        screens.click(u"season"_s);
        QVERIFY(screens.showing(u"pas téléchargée"_s));
    }

    void the_hero_goes_from_work_to_work_and_plays()
    {
        Library server;
        const auto at = [](const QString &video, int position) {
            return QJsonObject{{u"video"_s, video}, {u"season"_s, {}}, {u"episode"_s, {}},
                               {u"position"_s, position}};
        };
        server.others["/home"] = home({}, {}, {},
                                      {featured(u"movie-1"_s, u"Écume"_s, at(first, 40)),
                                       featured(u"movie-2"_s, u"Dunes"_s, at(second, 0)),
                                       featured(u"movie-3"_s, u"Grève"_s, {})});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        QCOMPARE(screens.showing(u"Reprendre"_s)->property("text").toString(), u"Reprendre"_s);
        // Nothing of it is on the disk: no button.
        screens.click(u"dot2"_s);
        QVERIFY(screens.showing(u"Grève"_s));
        QVERIFY(!screens.showing(u"Lecture"_s));
        screens.click(u"dot0"_s);
        QVERIFY(screens.showing(u"Écume"_s));
        screens.press(Qt::Key_Right);
        screens.press(Qt::Key_Right);
        QVERIFY(screens.showing(u"Dunes"_s));
        QVERIFY(screens.showing(u"Lecture"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QCOMPARE(screens.player->files(), QStringList{u"Sombre"_s});
    }

    void the_page_runs_under_the_wheel_and_the_keyboard()
    {
        Library server;
        server.others["/home"] = home({started(first, u"Brume"_s, 40, 60, 20)},
                                      {started(second, u"Marée"_s, 0, 60, 4)},
                                      {added(u"movie-3"_s, u"Écume"_s)});
        const Screens screens;
        QVERIFY(screens.active);
        QTRY_VERIFY(screens.showing(u"Brume"_s));
        screens.window->grabWindow();
        auto *view = screens.window->findChild<QQuickItem *>(u"view"_s);
        // Over a row, which only runs sideways.
        const QPointF over = screens.showing(u"Brume"_s)->mapToScene({10, 5});
        QWheelEvent wheel(over, screens.window->mapToGlobal(over), {}, {0, -240}, Qt::NoButton,
                          Qt::NoModifier, Qt::NoScrollPhase, false);
        QCoreApplication::sendEvent(screens.window, &wheel);
        QTRY_VERIFY(view->property("contentY").toDouble() > 50);
        QTRY_VERIFY(!view->property("moving").toBool());

        for (int i = 0; i < 3; ++i)
            screens.press(Qt::Key_Down);
        const QQuickItem *recent = screens.window->findChild<QQuickItem *>(u"recent"_s);
        QVERIFY(recent->hasFocus());
        QTRY_VERIFY(recent->mapToScene({0, recent->height()}).y() <= 720);
        for (int i = 0; i < 2; ++i)
            screens.press(Qt::Key_Up);
        QTRY_VERIFY(screens.window->findChild<QQuickItem *>(u"resume"_s)->mapToScene({}).y() >= 80);
    }

    void the_search_opens_over_the_page_and_closes()
    {
        Library server;
        server.others["/home"] = home({}, {}, {added(u"movie-3"_s, u"Écume"_s)});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        QVERIFY(!screens.showing(u"arrow_back"_s));
        QVERIFY(!screens.showing(u"field"_s));
        screens.click(u"search"_s);
        QVERIFY(!screens.showing(u"Écume"_s));
        QVERIFY(screens.showing(u"Cherche un titre"_s));
        QQuickItem *field = screens.showing(u"field"_s);
        QVERIFY(field->hasActiveFocus());
        QCOMPARE(QAccessible::queryAccessibleInterface(field)->text(QAccessible::Name),
                 u"Rechercher un titre ou un fichier"_s);
        // In the place of the magnifier, beside the tabs in the smallest window.
        QTRY_COMPARE(field->parentItem()->mapToScene({field->parentItem()->width(), 0}).x(), 904.0);
        QTRY_VERIFY(field->parentItem()->width() > 300);
        const QQuickItem *tab = screens.showing(u"Animés"_s);
        QVERIFY(field->parentItem()->mapToScene({}).x() >= tab->mapToScene({tab->width(), 0}).x());
        // Nothing to go down to: one still writes.
        screens.press(Qt::Key_Down);
        QVERIFY(field->hasActiveFocus());

        // Not by a key that is held, from the player.
        QKeyEvent held(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier, QString(), true);
        QCoreApplication::sendEvent(screens.window, &held);
        QVERIFY(screens.showing(u"field"_s));
        screens.type("i");
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.press(Qt::Key_Escape);
        QVERIFY(screens.showing(u"Écume"_s));
        QVERIFY(screens.window->findChild<QQuickItem *>(u"recent"_s)->hasActiveFocus());
        screens.press(Qt::Key_Escape);
        QVERIFY(screens.showing(u"Écume"_s));
        // Another one starts from nothing.
        screens.click(u"search"_s);
        QCOMPARE(field->property("text").toString(), QString());
        QVERIFY(!screens.showing(u"Sombre"_s));
        screens.click(u"arrow_back"_s);
        QVERIFY(screens.showing(u"Écume"_s));
        // A tab leaves it too.
        screens.click(u"search"_s);
        screens.click(u"Accueil"_s);
        QVERIFY(screens.showing(u"Écume"_s));
        QVERIFY(!screens.showing(u"field"_s));
    }

    void a_search_shows_the_titles_then_the_files_and_is_walked_by_the_keyboard()
    {
        Library server;
        server.others["/home"] = home({}, {}, {added(u"movie-9"_s, u"Écume"_s)});
        QJsonArray works;
        const QStringList categories{u"films"_s, u"series"_s, u"animes"_s};
        for (int i = 0; i < categories.size(); ++i) {
            QJsonObject work = added(u"movie-%1"_s.arg(i + 1), u"<b>Dune</b> %1"_s.arg(i + 1));
            work[u"category"_s] = categories[i];
            work[u"seen"_s] = i == 1;
            works.append(work);
        }
        const QJsonArray files{QJsonObject{{u"video"_s, first}, {u"title"_s, u"<i>dune.extrait</i>"_s},
                                           {u"folder"_s, u"Divers"_s}},
                               QJsonObject{{u"video"_s, second}, {u"title"_s, u"dune.fin"_s},
                                           {u"folder"_s, u"Divers"_s}}};
        server.others["/works?q=dune"] =
            QJsonDocument(QJsonObject{{u"works"_s, works}, {u"files"_s, files}}).toJson();
        server.others["/works/movie-2"] = whole(featured(u"movie-2"_s, u"Dune 2"_s, {}));
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        const auto isOn = [&](const QString &name) {
            const QQuickItem *item = screens.window->activeFocusItem();
            return item->objectName() == name || item->property("title").toString() == name;
        };
        // By the keyboard alone, past the tabs.
        screens.press(Qt::Key_Up);
        for (int i = 0; i < 4; ++i)
            screens.press(Qt::Key_Right);
        QVERIFY(isOn(u"search"_s));
        screens.press(Qt::Key_Left);
        QVERIFY(!isOn(u"search"_s));
        screens.press(Qt::Key_Right);
        screens.press(Qt::Key_Return);
        QVERIFY(isOn(u"field"_s));
        const qsizetype asked = server.requests.size();
        screens.type(" dune ");
        QTRY_VERIFY(screens.showing(u"dune.fin"_s));
        // Once, for the whole word.
        QCOMPARE(server.requests.size(), asked + 1);
        for (const QString &text :
             {u"Dans ta bibliothèque"_s, u"<b>Dune</b> 1"_s, u"Film · 2021"_s, u"Série · 2021"_s,
              u"Animé · 2021"_s, u"Vu"_s, u"Fichiers non reconnus"_s, u"<i>dune.extrait</i>"_s,
              u"Divers"_s})
            QVERIFY2(screens.showing(text), qPrintable(text));

        screens.press(Qt::Key_Return);
        QVERIFY(isOn(u"<b>Dune</b> 1"_s));
        screens.press(Qt::Key_Right);
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"Ada Brisant"_s));
        QVERIFY(!screens.showing(u"field"_s));
        // Back to the same card, and from the page of a title the magnifier leads back too.
        screens.press(Qt::Key_Escape);
        QVERIFY(isOn(u"<b>Dune</b> 2"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"Ada Brisant"_s));
        screens.click(u"search"_s);
        QVERIFY(isOn(u"field"_s));
        QVERIFY(screens.showing(u"dune.fin"_s));

        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Down);
        QVERIFY(isOn(u"<i>dune.extrait</i>"_s));
        screens.press(Qt::Key_Right);
        QTest::qWait(300);
        const auto *results = screens.showing(u"results"_s);
        const double place = results->property("contentY").toDouble();
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QCOMPARE(screens.player->files(), QStringList{u"Sombre"_s});
        screens.press(Qt::Key_Escape);
        QVERIFY(isOn(u"dune.fin"_s));
        QTest::qWait(300);
        QCOMPARE(results->property("contentY").toDouble(), place);
        screens.press(Qt::Key_Up);
        QVERIFY(isOn(u"<b>Dune</b> 2"_s));
        screens.press(Qt::Key_Up);
        QVERIFY(isOn(u"field"_s));
        // One page to leave, whatever was opened from it.
        screens.press(Qt::Key_Escape);
        QVERIFY(isOn(u"Écume"_s));
    }

    void the_answer_to_words_written_before_is_not_shown()
    {
        Library server;
        const auto one = [](const QByteArray &title) {
            return QByteArray(R"({"works":[],"files":[{"video":"0000000000000001","title":"?","folder":""}]})")
                .replace('?', title);
        };
        server.others["/works?q=ab"] = one("Nouveau");
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Aucun titre reconnu"_s));
        screens.click(u"search"_s);
        server.silent = true;
        screens.type("a");
        QVERIFY(screens.showing(loading));
        QTRY_COMPARE(server.requests.last(), "GET /works?q=a HTTP/1.1"_ba);
        const QPointer<QTcpSocket> late = server.held.last();
        server.silent = false;
        screens.type("b");
        QTRY_VERIFY(screens.showing(u"Nouveau"_s));
        if (late)
            late->write(httpResponse(one("Ancien")));
        QTest::qWait(200);
        QVERIFY(screens.showing(u"Nouveau"_s));
        QVERIFY(!screens.showing(u"Ancien"_s));

        // Nor is that of a page that was left, or of words that were erased.
        server.silent = true;
        screens.type("c");
        QTRY_COMPARE(server.requests.last(), "GET /works?q=abc HTTP/1.1"_ba);
        screens.click(u"erase"_s);
        QVERIFY(screens.showing(u"Cherche un titre"_s));
        QVERIFY(screens.showing(u"field"_s)->hasActiveFocus());
        screens.type("d");
        QTRY_COMPARE(server.requests.last(), "GET /works?q=d HTTP/1.1"_ba);
        screens.press(Qt::Key_Escape);
        for (const QPointer<QTcpSocket> &socket : std::as_const(server.held)) {
            if (socket)
                socket->write(httpResponse(one("Ancien")));
        }
        QTest::qWait(200);
        QVERIFY(screens.showing(u"Aucun titre reconnu"_s));
        QVERIFY(!screens.showing(u"Ancien"_s));
    }

    void a_search_that_finds_nothing_or_fails_says_so()
    {
        Library server;
        server.others["/works?q=zz"] = R"({"works":[],"files":[]})";
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Aucun titre reconnu"_s));
        screens.click(u"search"_s);
        screens.type("zz");
        QTRY_VERIFY(screens.showing(u"Aucun titre pour « zz »"_s));
        QVERIFY(screens.showing(u"Vérifie l’orthographe"_s));
        QVERIFY(screens.showing(u"search_off"_s));
        QVERIFY(!screens.showing(u"Réessayer"_s));

        for (int i = 0; i < 2; ++i)
            screens.press(Qt::Key_Backspace);
        QVERIFY(screens.showing(u"Cherche un titre"_s));
        server.refusal = httpResponse(R"({"error":"<i>base</i>"})", "503 Service Unavailable");
        screens.type("i");
        QTRY_VERIFY(screens.showing(u"<i>base</i>"_s));
        QVERIFY(!screens.showing(u"search_off"_s));
        QVERIFY(screens.showing(u"field"_s)->hasActiveFocus());
        server.refusal.clear();
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        QVERIFY(!screens.showing(u"Réessayer"_s));
        QTRY_COMPARE(screens.window->activeFocusItem()->property("title").toString(),
                     u"<b>Clair</b>"_s);

        // What was found before is not passed off as what is asked now.
        server.refusal = httpResponse({}, "500 Internal Server Error");
        screens.press(Qt::Key_Up);
        screens.type("j");
        QTRY_VERIFY(screens.showing(u"Le serveur a répondu 500."_s));
        QVERIFY(!screens.showing(u"Sombre"_s));
    }

    void enter_in_the_field_waits_for_the_cards_of_the_words_written()
    {
        Library server;
        server.others["/works?q=ij"] =
            R"({"works":[],"files":[{"video":"0000000000000002","title":"Nouveau","folder":""}]})";
        const Listed screens;
        screens.press(Qt::Key_Up);
        QVERIFY(screens.showing(u"field"_s)->hasActiveFocus());
        server.silent = true;
        screens.type("j");
        screens.press(Qt::Key_Return);
        // Asked at once, and the cards of before are not gone to.
        QTRY_COMPARE(server.requests.last(), "GET /works?q=ij HTTP/1.1"_ba);
        const qsizetype asked = server.requests.size();
        QVERIFY(screens.showing(u"field"_s)->hasActiveFocus());
        screens.press(Qt::Key_Return);
        QVERIFY(screens.showing(u"field"_s)->hasActiveFocus());
        QTest::qWait(400);
        QCOMPARE(server.requests.size(), asked);
        server.held.last()->write(httpResponse(server.others["/works?q=ij"]));
        QTRY_COMPARE(screens.window->activeFocusItem()->property("title").toString(), u"Nouveau"_s);

        // Not once one went on writing.
        screens.press(Qt::Key_Up);
        screens.press(Qt::Key_Backspace);
        screens.press(Qt::Key_Return);
        QTRY_COMPARE(server.requests.last(), "GET /works?q=i HTTP/1.1"_ba);
        server.silent = false;
        screens.type("j");
        QTRY_VERIFY(server.requests.last().contains("q=ij"));
        QTest::qWait(200);
        QVERIFY(screens.showing(u"field"_s)->hasActiveFocus());
    }

    void after_a_failed_search_the_cards_of_before_do_not_come_back()
    {
        Library server;
        const Listed screens;
        screens.press(Qt::Key_Up);
        server.refusal = httpResponse({}, "500 Internal Server Error");
        screens.type("j");
        QTRY_VERIFY(screens.showing(u"Le serveur a répondu 500."_s));
        server.silent = true;
        screens.type("k");
        QTRY_COMPARE(server.requests.last(), "GET /works?q=ijk HTTP/1.1"_ba);
        QVERIFY(!screens.showing(u"Sombre"_s));
        QVERIFY(!screens.showing(u"Aucun titre"_s));
        QVERIFY(screens.showing(loading));
        // Nor once it fails again, be it for the words of those cards.
        server.silent = false;
        for (int i = 0; i < 2; ++i)
            screens.press(Qt::Key_Backspace);
        QTRY_COMPARE(server.requests.last(), "GET /works?q=i HTTP/1.1"_ba);
        QTRY_VERIFY(screens.showing(u"Le serveur a répondu 500."_s));
        QVERIFY(!screens.showing(u"Sombre"_s));
        server.refusal.clear();
        screens.click(u"Réessayer"_s);
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
    }

    void up_from_a_failed_search_goes_to_the_field()
    {
        Library server;
        QJsonArray many;
        for (int i = 0; i < 40; ++i)
            many.append(added(u"movie-%1"_s.arg(i), u"Film %1"_s.arg(i)));
        server.others[found] =
            QJsonDocument(QJsonObject{{u"works"_s, many}, {u"files"_s, QJsonArray()}}).toJson();
        const Screens screens;
        screens.click(u"search"_s);
        screens.type("i");
        QTRY_VERIFY(screens.showing(u"results"_s));
        screens.showing(u"results"_s)->setProperty("contentY", 900);
        server.refusal = httpResponse({}, "500 Internal Server Error");
        screens.type("j");
        QTRY_VERIFY(screens.showing(u"Réessayer"_s));
        screens.press(Qt::Key_Down);
        QVERIFY(!screens.showing(u"field"_s)->hasActiveFocus());
        screens.press(Qt::Key_Up);
        QVERIFY(screens.showing(u"field"_s)->hasActiveFocus());
    }

    void enter_on_a_result_out_of_sight_brings_it_back()
    {
        Library server;
        QJsonArray many;
        for (int i = 0; i < 12; ++i)
            many.append(added(u"movie-%1"_s.arg(i), u"Film %1"_s.arg(i)));
        QJsonArray files;
        for (int i = 0; i < 30; ++i)
            files.append(QJsonObject{{u"video"_s, second}, {u"title"_s, u"Rush %1"_s.arg(i)},
                                     {u"folder"_s, {}}});
        server.others[found] =
            QJsonDocument(QJsonObject{{u"works"_s, many}, {u"files"_s, files}}).toJson();
        const Screens screens;
        screens.click(u"search"_s);
        screens.type("i");
        QTRY_VERIFY(screens.showing(u"Film 0"_s));
        QQuickItem *results = screens.showing(u"results"_s);
        const auto top = [&] { return screens.window->activeFocusItem()->mapToScene({}).y(); };
        // The works, run past; then the files, left under the window.
        screens.press(Qt::Key_Down);
        for (const double away : {3000.0, 0.0}) {
            if (away == 0) {
                while (!screens.window->activeFocusItem()->property("title").toString().startsWith(u"Rush"))
                    screens.press(Qt::Key_Down);
            }
            QTest::qWait(300);
            results->setProperty("contentY", away);
            QVERIFY(top() < 0 || top() > 720);
            screens.press(Qt::Key_Return);
            QTRY_VERIFY(top() >= 80 && top() < 600);
            QVERIFY(screens.showing(u"results"_s));
            QCOMPARE(screens.player->files(), QStringList());
        }
    }

    void a_list_that_cannot_be_read_is_said_over_an_empty_home_page()
    {
        Library server;
        const QByteArray videos = server.others["/videos"];
        server.others["/videos"] = "{}";
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"La réponse du serveur est illisible."_s));
        QCOMPARE(server.requests.value(1), "GET /home HTTP/1.1"_ba);
        server.others["/videos"] = videos;
        screens.click(u"Réessayer"_s);
        QTRY_VERIFY(screens.showing(u"Aucun titre reconnu"_s));
        QVERIFY(!screens.showing(u"Réessayer"_s));
    }

    void a_list_that_cannot_be_read_is_said_under_the_rows()
    {
        Library server;
        const QByteArray videos = server.others["/videos"];
        server.others["/videos"] = "{}";
        server.others["/home"] = home({}, {}, {added(u"movie-3"_s, u"Écume"_s)});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        QVERIFY(screens.showing(u"La réponse du serveur est illisible."_s));
        server.others["/videos"] = videos;
        QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
        QTRY_VERIFY(!screens.showing(u"illisible."_s));
        QVERIFY(screens.showing(u"Écume"_s));
    }

    void a_title_is_put_right_by_the_keyboard()
    {
        Mistaken server;
        server.others["/videos"] =
            R"({"videos":[{"id":"0000000000000001","name":"<b>ecume</b>.2021","folder":"Films",)"
            R"("kind":"film","title":"Écume","year":2021}],"skipped":[]})";
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"Ada Brisant"_s));
        const auto isOn = [&](const QString &name) {
            const QQuickItem *item = screens.window->activeFocusItem();
            return item->objectName() == name || item->property("label").toString() == name;
        };
        QTRY_VERIFY(isOn(u"resume"_s));
        screens.press(Qt::Key_Right);
        QVERIFY(isOn(u"Corriger le titre"_s));
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Up);
        QVERIFY(isOn(u"Corriger le titre"_s));
        screens.press(Qt::Key_Return);
        QVERIFY(isOn(u"sought"_s));
        // At once, and once.
        QTRY_VERIFY(screens.showing(u"<b>Écume</b> noire"_s));
        QCOMPARE(server.requests.count("GET /search?type=movie&q=%C3%89cume HTTP/1.1"), 1);
        for (const QString &text :
             {u"Quel est ce titre ?"_s, u"Fichier : <b>ecume</b>.2021"_s, u"Film · 2021"_s,
              u"Film · 1984 · Black Foam"_s, u"Annuler"_s, u"Valider"_s})
            QVERIFY2(screens.showing(text), qPrintable(text));

        // Nothing of the page under it is reached.
        for (const Qt::Key key : {Qt::Key_Up, Qt::Key_Tab, Qt::Key_Tab, Qt::Key_Tab, Qt::Key_Tab,
                                  Qt::Key_Tab, Qt::Key_Tab}) {
            screens.press(key);
            QVERIFY(!screens.window->findChild<QQuickItem *>(u"work"_s)->hasActiveFocus());
        }
        QVERIFY(isOn(u"sought"_s));
        screens.press(Qt::Key_Return);
        QVERIFY(isOn(u"Écume"_s));
        screens.press(Qt::Key_Up);
        QVERIFY(isOn(u"sought"_s));
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Down);
        QVERIFY(isOn(u"<b>Écume</b> noire"_s));
        screens.press(Qt::Key_Down);
        QVERIFY(isOn(u"Valider"_s));
        screens.press(Qt::Key_Left);
        QVERIFY(isOn(u"Annuler"_s));
        screens.press(Qt::Key_Right);
        screens.press(Qt::Key_Up);
        // Chosen, and not sent yet.
        screens.press(Qt::Key_Return);
        QVERIFY(isOn(u"Valider"_s));
        QCOMPARE(told(server).size(), 0);

        const qsizetype asked = server.requests.size();
        server.others["/home"] = home({}, {}, {added(u"movie-4"_s, u"Black Foam"_s)});
        screens.press(Qt::Key_Return);
        QTRY_COMPARE(told(server).size(), 1);
        QVERIFY(told(server).first().startsWith("/videos/0000000000000001/work"));
        QVERIFY(server.bodies[server.requests.indexOf("PUT /videos/0000000000000001/work HTTP/1.1")]
                    .contains("movie-4"));
        // The page of the other film is left, and the library read again, twice.
        QTRY_VERIFY(screens.showing(u"Black Foam"_s));
        QVERIFY(!screens.showing(u"Quel est ce titre ?"_s));
        QVERIFY(!screens.showing(u"Ada Brisant"_s));
        QVERIFY(screens.window->findChild<QQuickItem *>(u"recent"_s)->hasActiveFocus());
        QTRY_COMPARE_WITH_TIMEOUT(server.requests.mid(asked).count("GET /videos HTTP/1.1"), 2,
                                  patience);
    }

    void every_page_of_a_work_put_right_is_left()
    {
        Mistaken server;
        // Found by its title, and the list could not be read: the name of its file is not known.
        server.others["/videos"] = "{}";
        server.others[found] = QJsonDocument(QJsonObject{
            {u"works"_s, QJsonArray{added(u"movie-3"_s, u"Écume"_s)}},
            {u"files"_s, QJsonArray()}}).toJson();
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"Ada Brisant"_s));
        screens.click(u"search"_s);
        screens.type("i");
        QTRY_VERIFY(screens.showing(u"Dans ta bibliothèque"_s) && screens.showing(u"2021"_s));
        screens.click(u"2021"_s);
        QTRY_VERIFY(screens.showing(u"correct"_s));
        screens.click(u"correct"_s);
        QTRY_VERIFY(screens.showing(u"noire"_s));
        QVERIFY(!screens.showing(u"Fichier"_s));
        screens.click(u"noire"_s);
        screens.click(u"Valider"_s);
        QTRY_VERIFY(!screens.showing(u"Quel est ce titre ?"_s));
        QVERIFY(screens.showing(u"Dans ta bibliothèque"_s));
        screens.press(Qt::Key_Escape);
        QVERIFY(!screens.showing(u"Ada Brisant"_s));
        QVERIFY(screens.showing(u"Ajouts récents"_s));
    }

    void a_correction_ends_before_it_is_left_and_says_why_it_failed()
    {
        Mistaken server;
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"correct"_s));
        screens.click(u"correct"_s);
        QTRY_VERIFY(screens.showing(u"noire"_s));
        screens.click(u"noire"_s);
        QTRY_VERIFY(server.drawn());
        server.silent = true;
        screens.click(u"Valider"_s);
        QVERIFY(screens.showing(u"Enregistrement…"_s));
        QTRY_VERIFY(server.requests.last().startsWith("PUT "));
        const QPointer<QTcpSocket> held = server.held.last();
        // Nothing gives it up, nor sends it twice.
        screens.press(Qt::Key_Escape);
        screens.click(u"Annuler"_s);
        screens.click(u"Valider"_s);
        QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
        QTest::qWait(100);
        QVERIFY(screens.showing(u"Enregistrement…"_s));
        QCOMPARE(told(server).size(), 1);
        QCOMPARE(held->state(), QAbstractSocket::ConnectedState);
        server.silent = false;
        held->write(httpResponse(R"({"error":"rename the file first"})", "409 Conflict"));
        QTRY_VERIFY(screens.showing(u"il faut d’abord le renommer"_s));
        QVERIFY(!screens.showing(u"rename the file"_s));
        QVERIFY(screens.showing(u"noire"_s));
        screens.press(Qt::Key_Escape);
        QVERIFY(!screens.showing(u"Quel est ce titre ?"_s));
        // Where it was before the click.
        QCOMPARE(screens.window->activeFocusItem()->objectName(), u"resume"_s);
        // Nothing of it is left for the next time.
        screens.click(u"correct"_s);
        QVERIFY(screens.showing(u"Quel est ce titre ?"_s));
        QVERIFY(!screens.showing(u"renommer"_s));
        screens.click(u"Annuler"_s);
        QVERIFY(!screens.showing(u"Quel est ce titre ?"_s));
        screens.click(u"correct"_s);
        screens.click(u"shut"_s);
        QVERIFY(!screens.showing(u"Quel est ce titre ?"_s));
    }

    void other_words_do_not_keep_the_line_chosen_and_a_failed_search_is_tried_again()
    {
        Mistaken server;
        server.others["/search?type=movie&q=%C3%89cumes"] =
            candidates({candidate(u"movie-5"_s, u"Houle"_s, u"Houle"_s, 1990),
                        candidate(u"movie-6"_s, u"Ressac"_s, u"Ressac"_s, 1991)});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"correct"_s));
        screens.click(u"correct"_s);
        QTRY_VERIFY(screens.showing(u"noire"_s));
        screens.click(u"noire"_s);
        QCOMPARE(screens.showing(u"candidates"_s)->property("currentIndex").toInt(), 1);
        screens.showing(u"sought"_s)->forceActiveFocus();
        server.refusal = httpResponse({}, "503 Service Unavailable");
        screens.type("s");
        QTRY_VERIFY(screens.showing(u"La recherche sur TMDB est impossible"_s));
        // Without the keyboard too.
        server.refusal.clear();
        screens.click(u"Réessayer"_s);
        QTRY_VERIFY(screens.showing(u"Ressac"_s));
        QVERIFY(!screens.showing(u"Réessayer"_s));
        QVERIFY(screens.showing(u"candidates"_s)->hasActiveFocus());
        QCOMPARE(screens.showing(u"candidates"_s)->property("currentIndex").toInt(), 0);
    }

    void a_window_that_closes_waits_for_the_correction()
    {
        Mistaken server;
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"correct"_s));
        screens.click(u"correct"_s);
        QTRY_VERIFY(screens.showing(u"noire"_s));
        screens.window->setProperty("lastWaitTime", patience);
        QTRY_VERIFY(server.drawn());
        server.silent = true;
        screens.click(u"Valider"_s);
        QTRY_VERIFY(server.requests.last().startsWith("PUT "));
        screens.window->close();
        QVERIFY(screens.window->isVisible());
        server.held.last()->write(httpResponse({}, "204 No Content"));
        QTRY_VERIFY(!screens.window->isVisible());
    }

    void a_file_without_a_work_is_given_one_from_the_search()
    {
        Library server;
        const auto file = [](const QString &video, const QString &title, const QJsonValue &known) {
            return QJsonObject{{u"video"_s, video}, {u"title"_s, title}, {u"folder"_s, u"Divers"_s},
                               {u"recognised"_s, known}};
        };
        const QJsonObject known{{u"type"_s, u"tv"_s}, {u"title"_s, u"Marée"_s}};
        server.others[found] =
            QJsonDocument(QJsonObject{{u"works"_s, QJsonArray()},
                                      {u"files"_s, QJsonArray{file(first, u"rush"_s, {}),
                                                              file(second, u"Marée S01E02"_s, known)}}})
                .toJson();
        server.others["/search?type=tv&q=Mar%C3%A9e"] = candidates({});
        server.others["/images/a.jpg"] = poster();
        const Screens screens;
        screens.click(u"search"_s);
        screens.type("i");
        QTRY_VERIFY(screens.showing(u"Marée S01E02"_s));
        // Only one can be: the name of the other says nothing.
        QCOMPARE(screens.showing(u"correct"_s)->parentItem()->property("title").toString(),
                 u"Marée S01E02"_s);
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Right);
        screens.press(Qt::Key_Tab);
        QCOMPARE(screens.window->activeFocusItem()->objectName(), u"correct"_s);
        screens.press(Qt::Key_Return);
        QVERIFY(screens.showing(u"Ce fichier et ceux du même nom de série : Sombre"_s));
        QTRY_VERIFY(screens.showing(u"Aucun titre pour « Marée »"_s));
        // Nothing to send.
        screens.click(u"Valider"_s);
        QCOMPARE(told(server).size(), 0);

        // Another title, and one that cannot be sought.
        QQuickItem *field = screens.showing(u"sought"_s);
        field->forceActiveFocus();
        server.refusal = httpResponse(R"({"error":"away"})", "503 Service Unavailable");
        screens.type("s");
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"La recherche sur TMDB est impossible pour l’instant."_s));
        QVERIFY(field->hasActiveFocus());
        server.refusal.clear();
        server.others["/search?type=tv&q=Mar%C3%A9es"] =
            candidates({candidate(u"tv-9"_s, u"Marées"_s, u"Marées"_s, 2019)});
        // Enter asks for the same words again.
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"Série · 2019"_s));
        // A poster that is relayed does not stay under the name of the one the library keeps.
        QQuickItem *title = screens.showing(u"Série · 2019"_s);
        const auto pictures = title->parentItem()->findChildren<QQuickItem *>();
        QVERIFY(std::ranges::any_of(pictures, [](const QQuickItem *its) {
            return its->inherits("QQuickImage") && !its->property("source").toString().isEmpty()
                && !its->property("cache").toBool();
        }));
        // What is found for other words than those written is not sent.
        field->forceActiveFocus();
        screens.type("x");
        screens.click(u"Valider"_s);
        QTest::qWait(50);
        QCOMPARE(told(server).size(), 0);
        screens.press(Qt::Key_Backspace);
        screens.click(u"Valider"_s);
        QTRY_COMPARE(told(server).size(), 1);
        // The search is there still.
        QTRY_VERIFY(!screens.showing(u"Quel est ce titre ?"_s));
        QVERIFY(screens.showing(u"Marée S01E02"_s));
        QCOMPARE(screens.window->activeFocusItem()->objectName(), u"correct"_s);
    }

    void a_page_that_cannot_be_read_says_why_and_is_asked_again()
    {
        Library server;
        server.refusal = httpResponse(R"({"error":"<i>base</i>"})", "503 Service Unavailable");
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"ne peut pas lire sa bibliothèque : <i>base</i>"_s));
        // Enter tries again.
        screens.press(Qt::Key_Return);
        QVERIFY(screens.showing(loading));
        QVERIFY(!screens.showing(u"Réessayer"_s));
        QTRY_VERIFY(screens.showing(u"<i>base</i>"_s));
        server.refusal.clear();
        server.others["/home"] = home({}, {}, {added(u"movie-3"_s, u"Écume"_s)});
        screens.click(u"Réessayer"_s);
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        QVERIFY(!screens.showing(u"Réessayer"_s));
        // What is shown stays when the next reading fails.
        server.refusal = httpResponse({}, "500 Internal Server Error");
        const qsizetype asked = server.requests.size();
        QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
        QTRY_VERIFY(server.requests.size() >= asked + 2);
        QTest::qWait(200);
        QVERIFY(screens.showing(u"Écume"_s));
        QVERIFY(screens.showing(u"Le serveur a répondu 500."_s));
        // The keyboard still finds its way.
        screens.press(Qt::Key_Down);
        QVERIFY(screens.window->findChild<QQuickItem *>(u"recent"_s)->hasFocus());
    }

    void a_home_page_with_nothing_says_so()
    {
        Library server;
        {
            const Screens screens;
            QTRY_VERIFY(screens.showing(u"Aucun titre reconnu"_s));
        }
        server.others["/videos"] = R"({"videos":[],"skipped":[]})";
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Rien à regarder pour l’instant"_s));
        QVERIFY(screens.showing(u"video_library"_s));
        QVERIFY(screens.showing(u"Dépose des fichiers dans le dossier des médias."_s));
        // No button that would do nothing.
        for (const QString &none : {u"Réessayer"_s, u"Rechercher"_s, u"Dossiers illisibles"_s})
            QVERIFY2(!screens.showing(none), qPrintable(none));
    }

    void files_that_are_not_recognised_lead_to_the_search()
    {
        const Library server;
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Rechercher un fichier"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"field"_s));
        QVERIFY(screens.showing(u"field"_s)->hasActiveFocus());
        // A category has no such files to offer.
        screens.click(u"Films"_s);
        QTRY_VERIFY(screens.showing(u"Aucun film pour l’instant"_s));
        QVERIFY(!screens.showing(u"Rechercher un fichier"_s));
    }

    void an_empty_home_page_read_again_keeps_its_button_and_the_keyboard()
    {
        Library server;
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Rechercher un fichier"_s));
        QTRY_VERIFY(screens.showing(u"Rechercher un fichier"_s)->hasActiveFocus());
        server.silent = true;
        QMetaObject::invokeMethod(screens.window->findChild<Catalogue *>(), "refresh");
        QTRY_COMPARE(server.held.size(), 1);
        for (int asked = 1; asked <= 2; ++asked) {
            QTRY_COMPARE(server.held.size(), asked);
            QVERIFY(!screens.showing(loading));
            QVERIFY(screens.showing(u"Dossiers illisibles"_s));
            QVERIFY(screens.showing(u"Rechercher un fichier"_s)->hasActiveFocus());
            server.held.last()->write(
                httpResponse(server.others[asked == 1 ? "/videos" : "/home"]));
        }
    }

    void the_folders_that_cannot_be_read_are_said_on_the_home_page()
    {
        const QString missing = u"Dossiers illisibles ou vides (2) : <i>Perdu</i>, Illisible"_s;
        Library server;
        server.others["/videos"].replace("Perdu", "<i>Perdu</i>");
        const Screens screens;
        QTRY_VERIFY(screens.showing(missing));
        screens.click(u"Films"_s);
        QTRY_VERIFY(screens.showing(u"Aucun film"_s));
        QVERIFY(!screens.showing(missing));

        // Under the rows when there are some, where the keyboard goes.
        server.others["/home"] = home({}, {}, {added(u"movie-3"_s, u"Écume"_s)});
        screens.window->resize(960, 540);
        screens.click(u"Accueil"_s);
        QTRY_VERIFY(screens.showing(u"Écume"_s) && screens.showing(missing));
        const QQuickItem *said = screens.showing(missing);
        screens.press(Qt::Key_Down);
        for (int i = 0; i < 3; ++i)
            screens.press(Qt::Key_Down);
        QTRY_VERIFY(said->mapToScene({0, said->height()}).y() <= 540);

        // Hidden by another page, they still count in the height of this one.
        QTest::qWait(300);
        const double place = screens.view()->property("contentY").toDouble();
        QCOMPARE(place, screens.end());
        screens.click(u"search"_s);
        QTest::qWait(100);
        screens.press(Qt::Key_Escape);
        QTest::qWait(300);
        QCOMPARE(screens.view()->property("contentY").toDouble(), place);
    }

    void a_server_that_is_away_is_said_in_one_way_on_every_page()
    {
        Library server;
        server.others["/home"] = home({}, {}, {added(u"movie-3"_s, u"Écume"_s)});
        server.others["/works/movie-3"] = whole(featured(u"movie-3"_s, u"Écume"_s, {}));
        const quint16 port = server.serverPort();
        const auto away = [](const Screens &screens) {
            return screens.showing(u"Le serveur ne répond pas"_s) && screens.showing(u"cloud_off"_s)
                && screens.showing(u"Vérifie que le serveur est allumé et sur le même réseau."_s)
                && screens.showing(u"Réessayer"_s);
        };
        server.close();
        const Screens screens;
        QTRY_VERIFY(away(screens));
        QVERIFY(server.listen(QHostAddress::LocalHost, port));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        QVERIFY(!away(screens));

        server.close();
        screens.click(u"2021"_s);
        QTRY_VERIFY(away(screens));
        QVERIFY(server.listen(QHostAddress::LocalHost, port));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"Ada Brisant"_s));

        server.close();
        screens.click(u"search"_s);
        screens.type("i");
        QTRY_VERIFY(away(screens));
        QVERIFY(server.listen(QHostAddress::LocalHost, port));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
    }

    void what_flow_is_made_with_is_said_in_one_place()
    {
        Library server;
        server.others["/home"] = home({}, {}, {added(u"movie-3"_s, u"Écume"_s)});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        QVERIFY(!screens.showing(u"TMDB"_s));
        screens.press(Qt::Key_Up);
        for (int i = 0; i < 5; ++i)
            screens.press(Qt::Key_Right);
        QCOMPARE(screens.window->activeFocusItem()->objectName(), u"about"_s);
        screens.press(Qt::Key_Left);
        QCOMPARE(screens.window->activeFocusItem()->objectName(), u"search"_s);
        screens.press(Qt::Key_Right);
        screens.press(Qt::Key_Return);
        QVERIFY(screens.showing(u"This product uses TMDB and the TMDB APIs but is not endorsed, "
                                "certified, or otherwise approved by TMDB"_s));
        QVERIFY(screens.showing(u"Flow, version"_s));

        // The logo is drawn, its gradient from green to blue included.
        QQuickItem *logo = screens.showing(u"tmdb"_s);
        QTRY_COMPARE(logo->property("status").toInt(), 1);
        const QImage image = screens.window->grabWindow();
        const auto at = [&](double x, double y) {
            return image.pixelColor((logo->mapToScene({x * logo->width(), y * logo->height()})
                                     * image.devicePixelRatio()).toPoint());
        };
        const QColor left = at(0.03, 0.78);
        const QColor right = at(0.97, 0.22);
        QVERIFY2(left.green() > left.blue() && left.red() > 120, qPrintable(left.name()));
        QVERIFY2(right.blue() > right.green() && right.red() < 30, qPrintable(right.name()));

        // Asked again, it is not opened twice; and it is left as any page.
        screens.click(u"about"_s);
        screens.press(Qt::Key_Escape);
        QVERIFY(!screens.showing(u"This product uses TMDB"_s));
        QVERIFY(screens.showing(u"Écume"_s));
        screens.click(u"about"_s);
        QVERIFY(screens.showing(u"This product uses TMDB"_s));
        screens.click(u"search"_s);
        QVERIFY(!screens.showing(u"about"_s));
    }

    void choosing_a_video_shows_the_player()
    {
        const Library server;
        const Listed screens;
        QVERIFY(screens.active);
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.click(u"Sombre"_s);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QCOMPARE(screens.player->files(), QStringList{u"Sombre"_s});
        QVERIFY(screens.showing(back));
        QVERIFY(!screens.showing(u"Films"_s));

        // The keyboard does as much, from the card it was left on.
        screens.click(back);
        QVERIFY(screens.showing(u"Films"_s));
        screens.press(Qt::Key_Return);
        QCOMPARE(screens.player->files(), QStringList{u"<b>Clair</b>"_s});
        screens.press(Qt::Key_Escape);
        screens.press(Qt::Key_Right);
        screens.press(Qt::Key_Enter);
        QCOMPARE(screens.player->files(), QStringList{u"Sombre"_s});
    }

    void a_video_chosen_before_there_is_a_picture_waits_for_it()
    {
        const Library server;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        QTRY_VERIFY(screens.window->property("ready").toBool());
        screens.window->setProperty("ready", false);
        screens.click(u"Sombre"_s);
        QCOMPARE(screens.player->files(), QStringList());
        QVERIFY(screens.showing(loading));
        QMetaObject::invokeMethod(screens.window->findChild<QQuickItem *>(u"picture"_s), "ready",
                                  Q_ARG(bool, true));
        QCOMPARE(screens.player->files(), QStringList{u"Sombre"_s});
    }

    void a_video_that_stops_arriving_says_it_is_loading()
    {
        Library server;
        server.stall = server.others["/videos/0000000000000001/file"].size() / 10;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QTRY_VERIFY_WITH_TIMEOUT(screens.showing(loading), patience);
        QVERIFY(screens.player->settled());
        // The picture that was there stays.
        QVERIFY(screens.grey() > 180);

        // Nothing of the wait is left to the video chosen next.
        screens.press(Qt::Key_Escape);
        server.stall = std::numeric_limits<qsizetype>::max();
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QTRY_VERIFY_WITH_TIMEOUT(!screens.showing(loading), patience);
    }

    void a_jump_to_what_does_not_arrive_says_it_is_loading()
    {
        Library server;
        server.stall = server.others["/videos/0000000000000001/file"].size() / 2;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        screens.player->seek(45);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->property("waiting").toBool(), patience);
        // A jump that only takes a moment says nothing.
        QVERIFY(!screens.showing(loading));
        QTRY_VERIFY_WITH_TIMEOUT(screens.showing(loading), patience);
    }

    void a_video_the_server_does_not_send_can_be_tried_again()
    {
        Library server;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        server.refusal = httpResponse({}, "404 Not Found");
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.showing(u"le serveur ne l’envoie pas"_s), patience);
        server.refusal.clear();
        screens.click(u"Réessayer"_s);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QVERIFY(!screens.player->paused());
        QVERIFY(!screens.showing(u"Réessayer"_s));
    }

    void a_lost_connection_can_be_tried_again_and_plays()
    {
        Library server;
        server.cut = server.others["/videos/0000000000000001/file"].size() / 10;
        const Listed screens;
        // FFmpeg would try again for eleven seconds.
        const char *once[] = {"change-list", "stream-lavf-o", "append", "reconnect_delay_max=0",
                              nullptr};
        QCOMPARE(mpv_command(screens.player->handle().get(), once), 0);
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.showing(u"est perdue"_s), patience);
        QTRY_VERIFY(screens.player->paused());
        server.cut = std::numeric_limits<qsizetype>::max();
        // What the loss leaves is told to nobody.
        const qsizetype sent = told(server).size();
        screens.player->togglePause();
        screens.player->togglePause();
        QTest::qWait(200);
        QCOMPARE(told(server).size(), sent);
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled() && !screens.player->paused(), patience);
        QVERIFY(screens.player->error().isEmpty());
        QVERIFY(screens.player->position() > 1);
    }

    void without_opengl_it_is_said_and_one_can_leave()
    {
        const Library server;
        const Listed screens;
        QTRY_VERIFY(screens.window->property("ready").toBool());
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        QMetaObject::invokeMethod(screens.window->findChild<QQuickItem *>(u"picture"_s), "ready",
                                  Q_ARG(bool, false));
        screens.click(u"Sombre"_s);
        QVERIFY(screens.showing(u"OpenGL"_s));
        QVERIFY(!screens.showing(loading));
        QCOMPARE(screens.player->files(), QStringList());
        screens.press(Qt::Key_Escape);
        QVERIFY(screens.showing(u"Sombre"_s));
    }

    void escape_goes_back_and_stops()
    {
        const Library server;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);

        // Out of full screen first, however long the key is held.
        screens.press(Qt::Key_F);
        QCOMPARE(screens.window->visibility(), QWindow::FullScreen);
        screens.press(Qt::Key_Escape);
        QCOMPARE(screens.window->visibility(), QWindow::Windowed);
        QKeyEvent held(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier, QString(), true);
        QCoreApplication::sendEvent(screens.window, &held);
        QVERIFY(screens.showing(back));

        screens.press(Qt::Key_Escape);
        QVERIFY(screens.showing(u"Sombre"_s));
        QVERIFY(!screens.showing(back));
        QCOMPARE(screens.player->files(), QStringList());
        QVERIFY(!screens.player->settled());
    }

    void a_maximised_window_is_maximised_again_after_full_screen()
    {
        const Library server;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.window->showMaximized();
        screens.press(Qt::Key_Return);
        for (const Qt::Key key : {Qt::Key_F, Qt::Key_Escape}) {
            screens.press(Qt::Key_F);
            QCOMPARE(screens.window->visibility(), QWindow::FullScreen);
            screens.press(key);
            QCOMPARE(screens.window->visibility(), QWindow::Maximized);
        }
        screens.press(Qt::Key_F);
        screens.click(back);
        QCOMPARE(screens.window->visibility(), QWindow::Maximized);
    }

    void the_arrow_leaves_full_screen_too()
    {
        const Library server;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.press(Qt::Key_Return);
        screens.press(Qt::Key_F);
        screens.click(back);
        QVERIFY(screens.showing(u"Sombre"_s));
        QCOMPARE(screens.window->visibility(), QWindow::Windowed);
    }

    void a_silent_server_does_not_hold_anyone()
    {
        Library server;
        const Listed screens;
        QTRY_VERIFY(screens.window->property("ready").toBool());
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        server.silent = true;
        const qsizetype before = server.requests.size();
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(server.requests.size() > before, patience);
        QVERIFY(screens.showing(loading));
        screens.press(Qt::Key_Escape);
        QVERIFY(screens.showing(u"Sombre"_s));

        // Nor the film chosen next.
        server.silent = false;
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QVERIFY(!screens.showing(loading));
    }

    void the_picture_of_the_film_before_does_not_stay_under_the_next()
    {
        Library server;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.grey() > 180, patience);
        screens.press(Qt::Key_Escape);
        server.silent = true;
        screens.press(Qt::Key_Return);
        QVERIFY(screens.showing(loading));
        QVERIFY(screens.grey() < 40);
    }

    void a_long_name_leaves_room_for_the_progress_bar()
    {
        Library server;
        for (const QByteArray &list : {"/videos"_ba, found})
            server.others[list].replace("<b>Clair</b>", QByteArray(1000, 'a'));
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"aaa"_s));
        QVERIFY(screens.showing(u"aaa"_s)->width() < screens.window->width());
        screens.press(Qt::Key_Return);
        QVERIFY(screens.showing(u"1/1  aaa"_s)->width() <= screens.window->width() / 2);
    }

    void an_error_of_the_player_is_shown()
    {
        Library server;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        server.refusal = httpResponse({}, "404 Not Found");
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.showing(u"<b>Clair</b> : "_s), patience);
        QVERIFY(!screens.showing(loading));
        screens.press(Qt::Key_Escape);
        QVERIFY(screens.showing(u"Sombre"_s));
    }

    void an_address_that_is_refused_is_not_tried_again()
    {
        qputenv("FLOW_SERVER", "ftp://127.0.0.1");
        const Screens screens;
        QVERIFY(screens.showing(u"FLOW_SERVER"_s));
        QVERIFY(!screens.showing(u"Réessayer"_s));
        // Nor by a search.
        screens.click(u"search"_s);
        QVERIFY(!screens.showing(u"FLOW_SERVER"_s));
        screens.type("i");
        QTRY_VERIFY(screens.showing(u"FLOW_SERVER"_s));
        QVERIFY(!screens.showing(u"Réessayer"_s));
    }

    void with_files_given_the_player_is_shown()
    {
        const Library server;
        const QTemporaryDir folder;
        QFile file(folder.filePath(u"local.y4m"_s));
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.write(film(char(200)));
        file.close();
        const Screens screens({file.fileName()});
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QTRY_VERIFY(screens.grey() > 180);
        QCOMPARE(screens.player->files(), QStringList{u"local.y4m"_s});

        // There is no list to go back to, and no server to ask.
        QVERIFY(!screens.showing(back));
        screens.press(Qt::Key_Escape);
        QCOMPARE(screens.player->files(), QStringList{u"local.y4m"_s});
        QCOMPARE(server.requests, QList<QByteArray>());
    }

    void the_first_film_and_the_one_after_both_show_a_picture()
    {
        const Library server;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        QVERIFY(screens.grey() < 40);
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.grey() > 180, patience);
        screens.press(Qt::Key_Escape);
        QVERIFY(screens.grey() < 40);
        screens.press(Qt::Key_Right);
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.grey() > 70 && screens.grey() < 130, patience);
    }

    void a_video_is_played_under_the_name_of_the_list()
    {
        Library server;
        server.others["/videos"].replace(
            R"("name":"Sombre")",
            R"("name":"s01e02","kind":"episode","series":"Sombre","season":1,"episode":2)");
        const Listed screens;
        screens.press(Qt::Key_Right);
        screens.press(Qt::Key_Return);
        QCOMPARE(screens.player->files(), QStringList{u"Sombre · S1 E2"_s});
    }

    void a_started_file_says_what_is_left()
    {
        Library server;
        server.others["/videos"] = leftAt(120, 1700);
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"27 min"_s));
        QQuickItem *card = screens.window->activeFocusItem();
        QCOMPARE(QAccessible::queryAccessibleInterface(card)->text(QAccessible::Description),
                 u"Films, 27 min"_s);
        QVERIFY(card->property("progress").toDouble() > 0);
    }

    void choosing_it_starts_where_it_was()
    {
        Library server;
        server.others["/videos"] = leftAt(40, 60);
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"1 min"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        // Five seconds before the 40 where it was left.
        QVERIFY(screens.player->position() >= 34 && screens.player->position() < 39);
        // Left again before coming back to it: the place does not move back.
        screens.press(Qt::Key_Escape);
        QTest::qWait(200);
        QCOMPARE(told(server), QList<QByteArray>());
    }

    void a_file_that_has_not_loaded_has_no_position_to_tell()
    {
        Library server;
        server.others["/videos"] = leftAt(40, 60);
        const Listed screens;
        // What the screen says stands, not what the catalogue would refuse anyway.
        const QSignalSpy reached(screens.window->findChild<QQuickItem *>(u"playback"_s),
                                 SIGNAL(reached(double,double)));
        QVERIFY(reached.isValid());
        QTRY_VERIFY(screens.showing(u"Clair"_s));
        server.refusal = httpResponse({}, "404 Not Found");
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.showing(u"le serveur ne l’envoie pas"_s), patience);
        screens.press(Qt::Key_Escape);
        server.refusal.clear();
        server.silent = true;
        screens.press(Qt::Key_Return);
        screens.press(Qt::Key_Space);
        screens.press(Qt::Key_Escape);
        screens.press(Qt::Key_Return);
        QVERIFY(screens.window->close());
        QTest::qWait(200);
        QCOMPARE(reached.size(), 0);
        QCOMPARE(told(server), QList<QByteArray>());
    }

    void the_screen_is_held_only_while_a_video_plays()
    {
        const Library server;
        const Listed screens;
        const QObject *awake = screens.window->findChild<QObject *>(u"awake"_s);
        QVERIFY(awake);
        QVERIFY(!awake->property("on").toBool());
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.click(u"Sombre"_s);
        QTRY_VERIFY_WITH_TIMEOUT(awake->property("on").toBool(), patience);
        screens.press(Qt::Key_Space);
        QTRY_VERIFY(!awake->property("on").toBool());
        screens.press(Qt::Key_Space);
        QTRY_VERIFY(awake->property("on").toBool());
        screens.press(Qt::Key_Escape);
        QTRY_VERIFY(!awake->property("on").toBool());
    }

    void the_position_is_sent_on_the_way_out()
    {
        Library server;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QCOMPARE(told(server), QList<QByteArray>());

        // After a jump, then at a pause.
        screens.player->seek(35);
        QTRY_VERIFY_WITH_TIMEOUT(!told(server).isEmpty(), patience);
        QVERIFY(told(server).last().startsWith("/videos/0000000000000001/progress {\"duration\":60,"));
        QVERIFY(position(told(server).last()) >= 35);
        qsizetype sent = told(server).size();
        screens.press(Qt::Key_Space);
        QTRY_VERIFY(told(server).size() > sent);

        sent = told(server).size();
        server.others["/videos"] = leftAt(30, 1830);
        screens.press(Qt::Key_Escape);
        QTRY_VERIFY(told(server).size() > sent);
        // And the list says it, read again after.
        QTRY_VERIFY(screens.showing(u"30 min"_s));
    }

    void the_position_is_sent_every_ten_seconds()
    {
        Library server;
        Listed screens;
        playPastTheFirstSeconds(screens, server);
        const qsizetype sent = told(server).size();
        QTRY_VERIFY_WITH_TIMEOUT(told(server).size() > sent, patience);
        QVERIFY(position(told(server).last()) > 40);
    }

    void closing_the_window_tells_the_position_first()
    {
        Library server;
        Listed screens;
        playPastTheFirstSeconds(screens, server);
        pauseAndWait(screens, server);
        const qsizetype sent = told(server).size();
        // Longer than the test waits: the window leaves on the answer, not on the time.
        screens.window->setProperty("lastWaitTime", 2 * patience);
        QVERIFY(!screens.window->close());
        QVERIFY(screens.window->isVisible());
        QTRY_VERIFY_WITH_TIMEOUT(!screens.window->isVisible(), patience);
        QCOMPARE(told(server).size(), sent + 1);
    }

    void a_silent_server_does_not_keep_the_window_open()
    {
        Library server;
        Listed screens;
        playPastTheFirstSeconds(screens, server);
        pauseAndWait(screens, server);
        const qsizetype sent = told(server).size();
        server.silent = true;
        QVERIFY(!screens.window->close());
        QVERIFY(!screens.window->close());
        QTRY_VERIFY_WITH_TIMEOUT(!screens.window->isVisible(), patience);
        QCOMPARE(told(server).size(), sent + 1);
    }

    void closing_the_window_sends_what_the_server_could_not_take()
    {
        Library server;
        Listed screens;
        playPastTheFirstSeconds(screens, server);
        server.silent = true;
        const qsizetype held = server.held.size();
        screens.press(Qt::Key_Escape);
        QTRY_COMPARE(server.held.size(), held + 1);
        server.held.last()->write(httpResponse({}, "503 Service Unavailable"));
        QTRY_VERIFY_WITH_TIMEOUT(!screens.sending(), patience);
        server.silent = false;
        const qsizetype sent = told(server).size();
        screens.window->setProperty("lastWaitTime", 2 * patience);
        QVERIFY(!screens.window->close());
        QTRY_VERIFY_WITH_TIMEOUT(!screens.window->isVisible(), patience);
        QCOMPARE(told(server).size(), sent + 1);
        QCOMPARE(told(server).last(), told(server).at(sent - 1));
    }

    void the_list_is_read_again_when_the_window_comes_back()
    {
        Library server;
        Listed screens;
        QVERIFY(screens.active);
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        server.others[found].replace("Sombre", "Ailleurs");
        QWindow other;
        other.show();
        other.requestActivate();
        QVERIFY(QTest::qWaitForWindowActive(&other));
        screens.window->requestActivate();
        QTRY_VERIFY(screens.showing(u"Ailleurs"_s));
    }

    void a_list_grown_shorter_keeps_a_line_chosen()
    {
        Library server;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.press(Qt::Key_Right);
        screens.press(Qt::Key_Return);
        server.others["/videos"] = leftAt(40, 60);
        server.others[found] =
            R"({"works":[],"files":[{"video":"0000000000000001","title":"Clair","folder":"Films"}]})";
        screens.press(Qt::Key_Escape);
        QTRY_VERIFY(!screens.showing(u"Sombre"_s));
        screens.press(Qt::Key_Return);
        QCOMPARE(screens.player->files(), QStringList{u"Clair"_s});
    }

    void chosen_again_before_the_server_answers_it_starts_where_it_was_left()
    {
        Library server;
        Listed screens;
        playPastTheFirstSeconds(screens, server);
        screens.player->seek(45);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->position() >= 45
                                     && !screens.player->property("waiting").toBool(),
                                 patience);
        server.silent = true;
        screens.press(Qt::Key_Escape);
        QVERIFY(screens.showing(u"1 min"_s));
        server.silent = false;
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QVERIFY(screens.player->position() >= 39);
    }

    void a_shorter_file_under_the_same_name_starts_at_its_beginning()
    {
        Library server;
        server.others["/videos"] = leftAt(40, 60);
        server.others["/videos/0000000000000001/file"] = film(char(200), 35);
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"1 min"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled() && screens.player->position() < 10,
                                 patience);
        QTest::qWait(500);
        QVERIFY(!screens.player->paused());
        screens.press(Qt::Key_Escape);
        QCOMPARE(told(server), QList<QByteArray>());
    }

    void left_before_its_end_credits_it_is_taken_up_past_nine_tenths()
    {
        Library server;
        server.others["/videos"] =
            R"({"videos":[{"id":"0000000000000001","name":"Clair","folder":"Films",)"
            R"("seenFrom":34,"progress":{"position":33,"duration":35}}]})";
        server.others["/videos/0000000000000001/file"] = film(char(200), 35);
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"1 min"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled() && screens.player->position() >= 27,
                                 patience);
    }

    void what_a_jump_over_a_cut_leaves_is_not_told()
    {
        for (const int target : {45, 57}) {
            Library server;
            server.cut = server.others["/videos/0000000000000001/file"].size() / 10;
            Listed screens;
            const char *once[] = {"change-list", "stream-lavf-o", "append",
                                  "reconnect_delay_max=0", nullptr};
            QCOMPARE(mpv_command(screens.player->handle().get(), once), 0);
            QTRY_VERIFY(screens.showing(u"Sombre"_s));
            screens.press(Qt::Key_Return);
            QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
            screens.player->seek(target);
            QTRY_VERIFY_WITH_TIMEOUT(screens.showing(u"est perdue"_s), patience);
            QTest::qWait(200);
            QCOMPARE(told(server), QList<QByteArray>());
        }
    }

    void the_line_chosen_stays_chosen_when_the_list_changes()
    {
        Library server;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.press(Qt::Key_Right);
        screens.press(Qt::Key_Return);
        server.others[found].replace(
            R"("files":[)", R"("files":[{"video":"0000000000000003","title":"Neuf","folder":""},)");
        screens.press(Qt::Key_Escape);
        QTRY_VERIFY(screens.showing(u"Neuf"_s));
        screens.press(Qt::Key_Return);
        QCOMPARE(screens.player->files(), QStringList{u"Sombre"_s});
    }

    void a_renderer_built_again_goes_on_from_where_the_video_stood()
    {
        const Library server;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        screens.player->seek(30);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->position() >= 30, patience);

        // A window that is hidden gives its renderer up when told not to keep it.
        screens.window->setPersistentGraphics(false);
        screens.window->setPersistentSceneGraph(false);
        screens.window->hide();
        screens.window->show();
        QTRY_VERIFY_WITH_TIMEOUT(!screens.player->settled(), patience);
        QTRY_VERIFY_WITH_TIMEOUT(screens.player->settled(), patience);
        QVERIFY(screens.player->position() >= 29);
        QTRY_VERIFY_WITH_TIMEOUT(screens.grey() > 180, patience);
    }
};

int main(int argc, char *argv[])
{
    if (qEnvironmentVariableIsEmpty("DISPLAY") && qEnvironmentVariableIsEmpty("WAYLAND_DISPLAY"))
        qputenv("QT_QPA_PLATFORM", "offscreen");
    QQuickWindow::setGraphicsApi(QSGRendererInterface::OpenGL);
    QGuiApplication app(argc, argv);
    ScreensTest test;
    return QTest::qExec(&test, argc, argv);
}

#include "screens_test.moc"
