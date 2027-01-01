#include "awake.h"

#include <QDBusConnection>
#include <QSignalSpy>
#include <QTest>

using namespace Qt::StringLiterals;

// The desktop's part, on a bus of the test's own.
class Desktop : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.freedesktop.ScreenSaver")

public:
    QList<uint> held;
    uint given = 0;
    QList<uint> released;

public slots:
    uint Inhibit(const QString &, const QString &)
    {
        held.append(++given);
        return given;
    }
    void UnInhibit(uint cookie)
    {
        released.append(cookie);
        held.removeOne(cookie);
    }
};

class AwakeTest : public QObject
{
    Q_OBJECT

private slots:
    void the_screen_is_held_while_on()
    {
        // Nothing answers yet: a desktop without the service is left as it is.
        Awake awake;
        QSignalSpy changed(&awake, &Awake::onChanged);
        awake.setOn(true);
        awake.setOn(true);
        QCOMPARE(changed.count(), 1);
        QTest::qWait(200);

        Desktop desktop;
        QDBusConnection bus = QDBusConnection::connectToBus(QDBusConnection::SessionBus, u"desktop"_s);
        QVERIFY(bus.registerObject(u"/org/freedesktop/ScreenSaver"_s, &desktop,
                                   QDBusConnection::ExportAllSlots));
        QVERIFY(bus.registerService(u"org.freedesktop.ScreenSaver"_s));

        // The refused request left nothing to hand back.
        awake.setOn(false);
        QVERIFY(!awake.on());
        QTest::qWait(200);
        QCOMPARE(desktop.released, QList<uint>());

        awake.setOn(true);
        QTRY_COMPARE(desktop.held, QList<uint>{1});
        awake.setOn(false);
        QTRY_VERIFY(desktop.held.isEmpty());

        // Off again before the answer: what is given is handed back.
        awake.setOn(true);
        awake.setOn(false);
        QTRY_COMPARE(desktop.given, 2U);
        QTRY_VERIFY(desktop.held.isEmpty());

        // Off and on again before the answer: one request, kept.
        awake.setOn(true);
        awake.setOn(false);
        awake.setOn(true);
        QTRY_COMPARE(desktop.held, QList<uint>{3});
        QTest::qWait(200);
        QCOMPARE(desktop.given, 3U);
    }
};

QTEST_GUILESS_MAIN(AwakeTest)
#include "awake_test.moc"
