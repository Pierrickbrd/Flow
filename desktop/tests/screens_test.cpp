#include "catalogue.h"
#include "fileserver.h"
#include "player.h"

#include <mpv/client.h>

#include <QAccessible>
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

QJsonObject featured(const QString &id, const QString &title, const QJsonValue &resume)
{
    return {{u"id"_s, id}, {u"category"_s, u"series"_s}, {u"title"_s, title}, {u"year"_s, 2005},
            {u"rating"_s, 8.25}, {u"genres"_s, QJsonArray{u"Drame"_s, u"Mystère"_s}},
            {u"certification"_s, u"12"_s}, {u"seasons"_s, 2}, {u"endYear"_s, 2020},
            {u"overview"_s, u"Une ville sous la brume."_s}, {u"backdrop"_s, QString()},
            {u"logo"_s, {}}, {u"resume"_s, resume}};
}

const QString first = u"0000000000000001"_s;
const QString second = u"0000000000000002"_s;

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
                  {"/home", home()}};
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

    void click(const QString &text) const
    {
        // Drawn first: a Column places what it holds only then, and the click would miss it.
        window->grabWindow();
        const QQuickItem *item = showing(text);
        QVERIFY2(item, qPrintable(text));
        QTest::mouseClick(window, Qt::LeftButton, {},
                          item->mapToScene(item->boundingRect().center()).toPoint());
    }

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

// The same, on the plain list of every video.
class Listed : public Screens
{
public:
    Listed() { click(u"Toutes les vidéos"_s); }
};

const QString loading = u"Chargement…"_s;
const QString back = u"←"_s;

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
        QTRY_VERIFY(screens.window->findChild<QQuickItem *>(u"resume"_s)->hasFocus());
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

    void a_featured_work_with_nothing_to_play_leaves_the_keyboard_on_the_dots()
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
        screens.press(Qt::Key_Right);
        QVERIFY(screens.showing(u"Grève"_s));
        QCOMPARE(screens.window->activeFocusItem()->objectName(), u"dot1"_s);
        screens.press(Qt::Key_Return);
        QCOMPARE(screens.player->files(), QStringList());
        screens.press(Qt::Key_Left);
        QVERIFY(screens.showing(u"Écume"_s));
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
        screens.press(Qt::Key_Down);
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
        // What was added has no page yet: nothing happens.
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Return);
        QCOMPARE(screens.player->files(), QStringList());
    }

    void the_list_of_every_video_opens_over_the_page_and_closes()
    {
        Library server;
        server.others["/home"] = home({}, {}, {added(u"movie-3"_s, u"Écume"_s)});
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"Écume"_s));
        QVERIFY(!screens.showing(u"arrow_back"_s));
        screens.click(u"Toutes les vidéos"_s);
        QVERIFY(screens.showing(u"Sombre"_s));
        QVERIFY(!screens.showing(u"Écume"_s));
        // Not by a key that is held, from the player.
        QKeyEvent held(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier, QString(), true);
        QCoreApplication::sendEvent(screens.window, &held);
        QVERIFY(screens.showing(u"Sombre"_s));
        screens.press(Qt::Key_Escape);
        QVERIFY(screens.showing(u"Écume"_s));
        screens.press(Qt::Key_Escape);
        QVERIFY(screens.showing(u"Écume"_s));
        screens.click(u"Toutes les vidéos"_s);
        screens.click(u"arrow_back"_s);
        QVERIFY(screens.showing(u"Écume"_s));
        // A tab leaves it too.
        screens.click(u"Toutes les vidéos"_s);
        screens.click(u"Accueil"_s);
        QVERIFY(screens.showing(u"Écume"_s));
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
        QTRY_VERIFY(screens.showing(u"Aucune vidéo dans la bibliothèque"_s));
        QVERIFY(!screens.showing(u"Réessayer"_s));
    }

    void every_video_is_in_a_list()
    {
        const Library server;
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"<b>Clair</b>"_s));
        QCOMPARE(screens.showing(u"<b>Clair</b>"_s)->property("textFormat").toInt(),
                 int(Qt::PlainText));
        QVERIFY(screens.showing(u"Films"_s));
        QVERIFY(screens.showing(u"Sombre"_s));
        QVERIFY(screens.showing(u"Dossiers illisibles ou vides (2) : Perdu, Illisible"_s));
        QVERIFY(!screens.showing(back));
        QVERIFY(!screens.showing(loading));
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

        // The keyboard does as much, from the line it was left on.
        screens.click(back);
        QVERIFY(screens.showing(u"Films"_s));
        screens.press(Qt::Key_Up);
        screens.press(Qt::Key_Return);
        QCOMPARE(screens.player->files(), QStringList{u"<b>Clair</b>"_s});
        screens.press(Qt::Key_Escape);
        screens.press(Qt::Key_Down);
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

    void enter_on_a_line_scrolled_away_brings_it_back_and_plays_nothing()
    {
        Library server;
        QJsonArray videos;
        for (int i = 10; i < 40; ++i) {
            videos.append(QJsonObject{{u"id"_s, u"00000000000000%1"_s.arg(i)},
                                      {u"name"_s, u"Film %1"_s.arg(i)},
                                      {u"folder"_s, u"Films"_s}});
        }
        server.others["/videos"] = QJsonDocument(QJsonObject{{u"videos"_s, videos}}).toJson();
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Film 10"_s));
        screens.window->grabWindow();
        QQuickItem *list = screens.window->findChild<QQuickItem *>(u"videos"_s);
        QVERIFY(list);
        const double top = list->property("contentY").toDouble();
        QMetaObject::invokeMethod(list, "positionViewAtEnd");
        QVERIFY(list->property("contentY").toDouble() > top);
        screens.press(Qt::Key_Return);
        QCOMPARE(screens.player->files(), QStringList());
        QCOMPARE(list->property("contentY").toDouble(), top);
        screens.press(Qt::Key_Return);
        QCOMPARE(screens.player->files(), QStringList{u"Film 10"_s});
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
        server.others["/videos"].replace("<b>Clair</b>", QByteArray(1000, 'a'));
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

    void an_error_of_the_server_is_shown_and_can_be_tried_again()
    {
        Library server;
        server.refusal = httpResponse(R"({"error":"<i>disk</i>"})", "503 Service Unavailable");
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"ne peut pas lire ses vidéos : <i>disk</i>"_s));
        QVERIFY(!screens.showing(loading));
        screens.press(Qt::Key_Return);
        QVERIFY(screens.showing(loading));
        QTRY_VERIFY(screens.showing(u"<i>disk</i>"_s));
        server.refusal.clear();
        screens.click(u"Réessayer"_s);
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        QVERIFY(!screens.showing(u"Réessayer"_s));
    }

    void an_address_that_is_refused_is_not_tried_again()
    {
        qputenv("FLOW_SERVER", "ftp://127.0.0.1");
        const Listed screens;
        QVERIFY(screens.showing(u"FLOW_SERVER"_s));
        QVERIFY(!screens.showing(u"Réessayer"_s));
    }

    void an_empty_library_says_so()
    {
        Library server;
        server.others["/videos"] = R"({"videos":[],"skipped":[]})";
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Aucune vidéo"_s));
        QVERIFY(!screens.showing(u"illisibles"_s));
        screens.press(Qt::Key_Return);
        QVERIFY(!screens.showing(back));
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
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.grey() > 70 && screens.grey() < 130, patience);
    }

    void what_was_recognised_is_listed_read_out_and_given_to_the_player()
    {
        Library server;
        server.others["/videos"].replace(
            R"("name":"Sombre")",
            R"("name":"s01e02","kind":"episode","series":"Sombre","season":1,"episode":2)");
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"Sombre · S1 E2"_s));
        QQuickItem *row = screens.showing(u"Sombre · S1 E2"_s)->parentItem()->parentItem();
        QCOMPARE(QAccessible::queryAccessibleInterface(row)->text(QAccessible::Name),
                 u"Sombre · S1 E2"_s);
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Return);
        QCOMPARE(screens.player->files(), QStringList{u"Sombre · S1 E2"_s});
    }

    void a_started_video_says_what_is_left()
    {
        Library server;
        server.others["/videos"] = leftAt(120, 1700);
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"27 min"_s));
        QQuickItem *row = screens.showing(u"27 min"_s)->parentItem();
        QCOMPARE(QAccessible::queryAccessibleInterface(row)->text(QAccessible::Description),
                 u"27 minutes restantes"_s);
    }

    void one_minute_left_is_said_as_one()
    {
        Library server;
        server.others["/videos"] = leftAt(40, 60);
        const Listed screens;
        QTRY_VERIFY(screens.showing(u"1 min"_s));
        QQuickItem *row = screens.showing(u"1 min"_s)->parentItem();
        QCOMPARE(QAccessible::queryAccessibleInterface(row)->text(QAccessible::Description),
                 u"1 minute restante"_s);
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
        server.others["/videos"].replace("Sombre", "Ailleurs");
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
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Return);
        server.others["/videos"] = leftAt(40, 60);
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
        screens.press(Qt::Key_Down);
        screens.press(Qt::Key_Return);
        server.others["/videos"].replace(R"({"videos":[)",
                                         R"({"videos":[{"id":"0000000000000003","name":"Neuf"},)");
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
