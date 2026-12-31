#include "videoitem.h"

#include <mpv/client.h>

#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>

using namespace Qt::StringLiterals;

// The one test that needs a screen: a real window, a real OpenGL, and a picture read back.
class VideoItemTest : public QObject
{
    Q_OBJECT

private:
    static bool lit(const QImage &image)
    {
        for (int x = 0; x < image.width(); ++x) {
            if (qGray(image.pixel(x, image.height() / 2)) > 60)
                return true;
        }
        return false;
    }

private slots:
    void what_mpv_plays_reaches_the_window()
    {
        if (QGuiApplication::platformName() == u"offscreen"_s)
            QSKIP("no screen to draw on");
        Player player;
        mpv_set_property_string(player.handle().get(), "ao", "null");
        mpv_set_property_string(player.handle().get(), "msg-level", "all=v");
        mpv_set_property_string(player.handle().get(), "terminal", "yes");
        QQuickWindow window;
        window.setColor(Qt::black);
        window.resize(160, 90);
        VideoItem item;
        item.setParentItem(window.contentItem());
        item.setSize(window.size());
        item.setProperty("player", QVariant::fromValue(&player));
        const QSignalSpy ready(&item, &VideoItem::ready);
        window.show();
        QTRY_COMPARE(ready.count(), 1);
        QVERIFY(ready.first().first().toBool());
        QVERIFY(!lit(window.grabWindow()));
        // The size of the window: libmpv 0.41 alone, drawing with Mesa's llvmpipe, garbles about
        // two pictures in five that it has to scale down. CI draws with llvmpipe too, but its
        // libmpv is 0.37: probably the same there, not proven. Scaling down is no longer covered.
        player.open({u"av://lavfi:testsrc=size=160x90:duration=30:rate=25"_s});
        const bool shown = QTest::qWaitFor([&window] { return lit(window.grabWindow()); }, 5000);
        QVERIFY2(shown, qPrintable(u"at %1 s, %2\n%3"_s.arg(player.position())
                                       .arg(player.error(), player.info())));

        // mpv draws for one item at a time: a second one is told it cannot.
        VideoItem second;
        second.setParentItem(window.contentItem());
        second.setSize(window.size());
        second.setProperty("player", QVariant::fromValue(&player));
        const QSignalSpy refused(&second, &VideoItem::ready);
        QTRY_COMPARE(refused.count(), 1);
        QVERIFY(!refused.first().first().toBool());
        window.grabWindow();
    }
};

int main(int argc, char *argv[])
{
    if (qEnvironmentVariableIsEmpty("DISPLAY") && qEnvironmentVariableIsEmpty("WAYLAND_DISPLAY"))
        qputenv("QT_QPA_PLATFORM", "offscreen");
    QQuickWindow::setGraphicsApi(QSGRendererInterface::OpenGL);
    QGuiApplication app(argc, argv);
    VideoItemTest test;
    return QTest::qExec(&test, argc, argv);
}

#include "videoitem_test.moc"
