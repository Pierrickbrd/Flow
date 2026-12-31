#include "fileserver.h"
#include "player.h"

#include <mpv/client.h>

#include <QFile>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlApplicationEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QRegularExpression>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

// A minute of one grey, uncompressed: no media file has to live in the repository.
QByteArray film(char luma)
{
    constexpr int width = 160;
    constexpr int height = 90;
    const QByteArray frame = "FRAME\n" + QByteArray(width * height, luma)
        + QByteArray(width * height / 2, char(128));
    return "YUV4MPEG2 W160 H90 F5:1 Ip A1:1 C420jpeg\n" + frame.repeated(60 * 5);
}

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
                   R"("skipped":["Perdu","Illisible"]})"}};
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
        window->resize(640, 360);
        window->requestActivate();
        active = QTest::qWaitForWindowActive(window);
    }

    // What is on the screen and holds this text.
    QQuickItem *showing(const QString &text) const { return find(window->contentItem(), text); }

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
        if (item->property("text").toString().contains(text))
            return item;
        const QList<QQuickItem *> children = item->childItems();
        for (QQuickItem *child : children) {
            if (QQuickItem *found = find(child, text))
                return found;
        }
        return nullptr;
    }
};

const QString loading = u"Chargement…"_s;
const QString back = u"←"_s;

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

    void without_files_the_library_is_shown()
    {
        const Library server;
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"<b>Clair</b>"_s));
        QCOMPARE(screens.showing(u"<b>Clair</b>"_s)->property("textFormat").toInt(),
                 int(Qt::PlainText));
        QVERIFY(screens.showing(u"Films"_s));
        QVERIFY(screens.showing(u"Sombre"_s));
        QVERIFY(screens.showing(u"Dossiers illisibles (2) : Perdu, Illisible"_s));
        QVERIFY(!screens.showing(back));
        QVERIFY(!screens.showing(loading));
    }

    void choosing_a_video_shows_the_player()
    {
        const Library server;
        const Screens screens;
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
        const Screens screens;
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
        const Screens screens;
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
        const Screens screens;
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
        const Screens screens;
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
        const Screens screens;
        // FFmpeg would try again for eleven seconds.
        const char *once[] = {"change-list", "stream-lavf-o", "append", "reconnect_delay_max=0",
                              nullptr};
        QCOMPARE(mpv_command(screens.player->handle().get(), once), 0);
        QTRY_VERIFY(screens.showing(u"Sombre"_s));
        screens.press(Qt::Key_Return);
        QTRY_VERIFY_WITH_TIMEOUT(screens.showing(u"est perdue"_s), patience);
        QTRY_VERIFY(screens.player->paused());
        server.cut = std::numeric_limits<qsizetype>::max();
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
        const Screens screens;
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
        const Screens screens;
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
        const Screens screens;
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
        const Screens screens;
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
        const Screens screens;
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
        const Screens screens;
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
        const Screens screens;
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
        const Screens screens;
        QTRY_VERIFY(screens.showing(u"aaa"_s));
        QVERIFY(screens.showing(u"aaa"_s)->width() < screens.window->width());
        screens.press(Qt::Key_Return);
        QVERIFY(screens.showing(u"1/1  aaa"_s)->width() <= screens.window->width() / 2);
    }

    void an_error_of_the_player_is_shown()
    {
        Library server;
        const Screens screens;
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
        const Screens screens;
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
        const Screens screens;
        QVERIFY(screens.showing(u"FLOW_SERVER"_s));
        QVERIFY(!screens.showing(u"Réessayer"_s));
    }

    void an_empty_library_says_so()
    {
        Library server;
        server.others["/videos"] = R"({"videos":[],"skipped":[]})";
        const Screens screens;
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
        const Screens screens;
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

    void a_renderer_built_again_goes_on_from_where_the_video_stood()
    {
        const Library server;
        const Screens screens;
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
