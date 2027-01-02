#include <QLibraryInfo>
#include <QAccessible>
#include <QColor>
#include <QFontInfo>
#include <QGuiApplication>
#include <QImage>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QRegularExpression>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

// Parts laid in a window of 800 by 600, as a screen would write them.
class Scene
{
public:
    explicit Scene(const QString &parts)
    {
        // Named as a file of the module, which sees the others without an import.
        QQmlComponent component(&engine);
        component.setData(u"import QtQuick\nimport QtQuick.Window\nWindow { width: 800; height: 600;"
                          "visible: true; color: Theme.paper\n%1\n}"_s.arg(parts).toUtf8(),
                          QUrl(u"qrc:/qt/qml/Flow/Scene.qml"_s));
        window.reset(qobject_cast<QQuickWindow *>(component.create()));
        if (!window)
            qFatal("%s", qPrintable(component.errorString()));
        window->requestActivate();
        active = QTest::qWaitForWindowActive(window.get());
    }

    QQuickItem *item(const QString &name) const { return find(window->contentItem(), name); }

    void press(Qt::Key key) const { QTest::keyClick(window.get(), key); }

    void click(const QQuickItem *item) const
    {
        QTest::mouseClick(window.get(), Qt::LeftButton, {}, middle(item));
    }

    void hover(const QQuickItem *item) const { QTest::mouseMove(window.get(), middle(item)); }

    // The colour at a place of this item.
    QColor at(const QQuickItem *item, qreal x, qreal y) const
    {
        const QImage image = window->grabWindow();
        return image.pixelColor((item->mapToScene({x, y}) * image.devicePixelRatio()).toPoint());
    }

    QQmlEngine engine;
    std::unique_ptr<QQuickWindow> window;
    bool active = false;

private:
    static QPoint middle(const QQuickItem *item)
    {
        return item->mapToScene(item->boundingRect().center()).toPoint();
    }

    // By objectName, or by the text it shows.
    static QQuickItem *find(QQuickItem *item, const QString &name)
    {
        if (!item->isVisible())
            return nullptr;
        if (item->objectName() == name || item->property("text").toString() == name)
            return item;
        const QList<QQuickItem *> children = item->childItems();
        for (QQuickItem *child : children) {
            if (QQuickItem *found = find(child, name))
                return found;
        }
        return nullptr;
    }
};

QFontInfo fontOf(const QQuickItem *text)
{
    return QFontInfo(text->property("font").value<QFont>());
}

const QString rail = uR"(
    Rail {
        objectName: "rail"
        property int chosen: -1
        width: parent.width
        title: "Ajouts récents"
        pictureHeight: Theme.posterHeight
        model: 500
        delegate: Poster {
            required property int index
            objectName: "poster" + index
            title: "Titre " + index
            onClicked: ListView.view.parent.chosen = index
        }
    }
)"_s;

} // namespace

// The parts the screens are made of, each alone in a real window.
class PartsTest : public QObject
{
    Q_OBJECT

private:
    QTemporaryDir folder;
    QString red;

private slots:
    void initTestCase()
    {
        if (QGuiApplication::platformName() == u"offscreen"_s)
            QSKIP("no screen to draw on");
        QImage image(20, 20, QImage::Format_RGB32);
        image.fill(Qt::red);
        red = folder.filePath(u"red.png"_s);
        QVERIFY(image.save(red));
    }

    // A binding loop, or a property that is not there.
    void init() { QTest::failOnWarning(QRegularExpression(u"\\.qml:"_s)); }

    void the_fonts_are_the_ones_carried()
    {
        const Scene scene(uR"(
            Text { text: "regular"; font { family: Theme.textFont; pixelSize: 15 } }
            Text { text: "strong"; font { family: Theme.textFont; weight: Font.DemiBold } }
            Text { text: "heading"; font { family: Theme.titleFont; weight: Font.Bold } }
            Icon { name: "play_arrow"; size: 24 }
            Icon { name: "chevron_right"; size: 24 }
        )"_s);
        QCOMPARE(fontOf(scene.item(u"regular"_s)).family(), u"Inter"_s);
        QCOMPARE(fontOf(scene.item(u"strong"_s)).family(), u"Inter"_s);
        QCOMPARE(fontOf(scene.item(u"heading"_s)).family(), u"Barlow Condensed"_s);
        // One drawing, as wide as it is high: a name not understood is a word, far wider.
        for (const QString &name : {u"play_arrow"_s, u"chevron_right"_s}) {
            QCOMPARE(fontOf(scene.item(name)).family(), u"Material Icons Round"_s);
            QCOMPARE(scene.item(name)->implicitWidth(), 24);
        }
    }

    void a_button_answers_the_pointer_the_keyboard_and_a_screen_reader_data()
    {
        QTest::addColumn<QString>("part");
        QTest::addColumn<QString>("name");
        QTest::newRow("main") << uR"(PillButton { text: "Lire"; icon: "play_arrow"; primary: true;)"_s << u"Lire"_s;
        QTest::newRow("second") << uR"(PillButton { text: "Détails";)"_s << u"Détails"_s;
        QTest::newRow("round") << uR"(IconButton { icon: "search"; name: "Rechercher";)"_s << u"Rechercher"_s;
        QTest::newRow("poster") << uR"(Poster { title: "Le Phare";)"_s << u"Le Phare"_s;
        QTest::newRow("wide") << uR"(WideCard { title: "Le Phare";)"_s << u"Le Phare"_s;
    }

    void a_button_answers_the_pointer_the_keyboard_and_a_screen_reader()
    {
        QFETCH(const QString, part);
        QFETCH(const QString, name);
        const Scene scene(part + uR"( objectName: "part"; x: 40; y: 40 })"_s);
        QVERIFY(scene.active);
        QQuickItem *button = scene.item(u"part"_s);
        QSignalSpy clicked(button, SIGNAL(clicked()));
        QVERIFY(!scene.item(u"ring"_s));

        scene.click(button);
        QCOMPARE(clicked.size(), 1);
        scene.press(Qt::Key_Tab);
        QVERIFY(button->hasActiveFocus());
        QVERIFY(scene.item(u"ring"_s));
        for (const Qt::Key key : {Qt::Key_Return, Qt::Key_Enter, Qt::Key_Space})
            scene.press(key);
        QCOMPARE(clicked.size(), 4);
        // Held down, a key chooses once; another key does nothing.
        QKeyEvent held(QEvent::KeyPress, Qt::Key_Return, {}, {}, true);
        QCoreApplication::sendEvent(scene.window.get(), &held);
        scene.press(Qt::Key_A);
        QCOMPARE(clicked.size(), 4);

        QAccessibleInterface *read = QAccessible::queryAccessibleInterface(button);
        QVERIFY(read);
        QCOMPARE(read->role(), QAccessible::Button);
        QCOMPARE(read->text(QAccessible::Name), name);
        read->actionInterface()->doAction(QAccessibleActionInterface::pressAction());
        QCOMPARE(clicked.size(), 5);
    }

    void a_button_lights_up_under_the_pointer()
    {
        const Scene scene(uR"(
            PillButton { objectName: "pill"; x: 40; y: 40; text: "Lire"; primary: true }
            IconButton { objectName: "round"; x: 40; y: 140; icon: "search"; name: "Rechercher" }
        )"_s);
        for (const QString &name : {u"pill"_s, u"round"_s}) {
            const QQuickItem *button = scene.item(name);
            QTest::mouseMove(scene.window.get(), {700, 500});
            const QColor rest = scene.at(button, button->width() / 2, 4);
            scene.hover(button);
            QTRY_VERIFY(scene.at(button, button->width() / 2, 4).lightness() > rest.lightness());
        }
        QCOMPARE(scene.item(u"pill"_s)->height(), 44);
        QCOMPARE(scene.item(u"round"_s)->width(), 44);
    }

    void a_card_shows_its_picture_cut_to_its_rounding()
    {
        const Scene scene(uR"(Poster {
            objectName: "card"; x: 40; y: 40; title: "Le Phare"; subtitle: "<b>2024</b>"
            image: "%1"
        })"_s.arg(QUrl::fromLocalFile(red).toString()));
        const QQuickItem *card = scene.item(u"card"_s);
        QTRY_COMPARE(scene.at(card, 80, 100), QColor(Qt::red));
        QCOMPARE(scene.at(card, 1, 1), QColor(u"#0b1010"_s));
        QVERIFY(!scene.item(u"fallback"_s));
        // Nothing of a mention is there without one.
        QVERIFY(!scene.item(u"shade"_s));
        QVERIFY(!scene.item(u"progress"_s));
        QCOMPARE(scene.item(u"<b>2024</b>"_s)->property("textFormat").toInt(), int(Qt::PlainText));
        QCOMPARE(card->height(), 254 + 12 + 20 + 4 + 18);
    }

    void without_a_picture_a_card_shows_its_title()
    {
        const Scene scene(uR"(WideCard { title: "<i>Le Phare</i>" })"_s);
        const QQuickItem *fallback = scene.item(u"fallback"_s);
        QVERIFY(fallback);
        QCOMPARE(fallback->property("text").toString(), u"<i>Le Phare</i>"_s);
        QCOMPARE(fallback->property("textFormat").toInt(), int(Qt::PlainText));
    }

    void a_picture_that_fails_is_asked_for_again()
    {
        const QString late = folder.filePath(u"late.png"_s);
        const Scene scene(uR"(Picture {
            objectName: "picture"; width: 100; height: 100; title: "Le Phare"
        })"_s);
        QQuickItem *picture = scene.item(u"picture"_s);
        // Given once the window is there: Qt asks twice for what it holds as it opens.
        QTest::ignoreMessage(QtWarningMsg, QRegularExpression(u"Cannot open"_s));
        picture->setProperty("source", QUrl::fromLocalFile(late));
        QTRY_VERIFY(picture->property("failed").toBool());
        QVERIFY(scene.item(u"fallback"_s));
        QVERIFY(QFile::copy(red, late));
        picture->setProperty("retryTime", 10);
        QTRY_VERIFY(!scene.item(u"fallback"_s));
        QVERIFY(!picture->property("failed").toBool());
    }

    void a_card_says_what_is_left_and_how_far_it_is()
    {
        const Scene scene(uR"(WideCard {
            objectName: "card"; title: "Le Phare"; subtitle: "S1 · É2"; summary: "Un gardien."
            mention: "27 min"; progress: 0.25
        })"_s);
        QQuickItem *card = scene.item(u"card"_s);
        QVERIFY(scene.item(u"27 min"_s));
        QVERIFY(scene.item(u"Un gardien."_s));
        const QQuickItem *line = scene.item(u"progress"_s);
        QVERIFY(line);
        QCOMPARE(scene.at(line, line->width() * 0.2, 2), QColor(u"#0cb5bc"_s));
        QCOMPARE(scene.at(line, line->width() * 0.3, 2), QColor(u"#273231"_s));
        const QAccessibleInterface *read = QAccessible::queryAccessibleInterface(card);
        QCOMPARE(read->text(QAccessible::Description), u"S1 · É2, 27 min, Un gardien."_s);
        // A server that says more than the whole does not draw outside the line.
        card->setProperty("progress", 7);
        QCOMPARE(line->childItems().constFirst()->width(), line->width());
    }

    void a_progress_line_is_read_as_one()
    {
        const Scene scene(uR"(ProgressLine { objectName: "line"; width: 200; value: 0.5 })"_s);
        QAccessibleInterface *read = QAccessible::queryAccessibleInterface(scene.item(u"line"_s));
        QVERIFY(read);
        QCOMPARE(read->role(), QAccessible::ProgressBar);
        QCOMPARE(read->text(QAccessible::Name), u"Progression"_s);
        QAccessibleValueInterface *value = read->valueInterface();
        if (!value && QLibraryInfo::version() < QVersionNumber(6, 5))
            QSKIP("this Qt gives a progress bar no value to read");
        QVERIFY(value);
        QCOMPARE(value->currentValue().toDouble(), 0.5);
        QCOMPARE(value->maximumValue().toDouble(), 1);
    }

    void only_a_card_that_plays_shows_it_under_the_pointer()
    {
        const Scene scene(uR"(
            WideCard { objectName: "wide"; title: "Le Phare" }
            Poster { objectName: "poster"; x: 400; title: "Le Phare" }
        )"_s);
        QVERIFY(!scene.item(u"play"_s));
        scene.hover(scene.item(u"poster"_s));
        QVERIFY(!scene.item(u"play"_s));
        scene.hover(scene.item(u"wide"_s));
        QTRY_VERIFY(scene.item(u"play"_s));
    }

    void what_is_not_on_the_disk_is_grey_and_cannot_be_played()
    {
        const Scene scene(uR"(WideCard {
            objectName: "card"; title: "Le Phare"; absent: true; mention: "Pas téléchargé"
            image: "%1"
        })"_s.arg(QUrl::fromLocalFile(red).toString()));
        QQuickItem *card = scene.item(u"card"_s);
        QSignalSpy clicked(card, SIGNAL(clicked()));
        QTRY_VERIFY(!scene.item(u"fallback"_s));
        const QColor colour = scene.at(card, 40, 40);
        QCOMPARE(colour.hslSaturation(), 0);
        scene.hover(card);
        scene.click(card);
        scene.press(Qt::Key_Tab);
        scene.press(Qt::Key_Return);
        QVERIFY(!scene.item(u"play"_s));
        QAccessibleInterface *read = QAccessible::queryAccessibleInterface(card);
        QCOMPARE(read->role(), QAccessible::StaticText);
        read->actionInterface()->doAction(QAccessibleActionInterface::pressAction());
        QCOMPARE(clicked.size(), 0);
    }

    void what_is_seen_is_a_little_darker()
    {
        const Scene scene(uR"(Poster {
            objectName: "card"; title: "Le Phare"; seen: true; image: "%1"
        })"_s.arg(QUrl::fromLocalFile(red).toString()));
        QTRY_VERIFY(!scene.item(u"fallback"_s));
        const int left = scene.at(scene.item(u"card"_s), 80, 100).red();
        QVERIFY2(left > 190 && left < 210, qPrintable(QString::number(left)));
    }

    void a_rail_goes_on_at_its_arrow_until_its_end()
    {
        const Scene scene(QString(rail).replace(u"500"_s, u"6"_s));
        // Four posters and a part of the fourth in 800: the arrow is there, over a fade.
        const QQuickItem *arrow = scene.item(u"arrow"_s);
        QVERIFY(arrow);
        QVERIFY(scene.item(u"fade"_s));
        QCOMPARE(scene.item(u"poster0"_s)->mapToScene({}).x(), 56);
        QCOMPARE(scene.item(u"Ajouts récents"_s)->mapToScene({}).x(), 56);
        QCOMPARE(QAccessible::queryAccessibleInterface(const_cast<QQuickItem *>(arrow))
                     ->text(QAccessible::Name), u"Suite de « Ajouts récents »"_s);

        // The first that was cut is now the first.
        scene.click(arrow);
        QTRY_VERIFY(!scene.item(u"arrow"_s));
        QVERIFY(!scene.item(u"fade"_s));
        const QQuickItem *last = scene.item(u"poster5"_s);
        QVERIFY(last);
        QTRY_COMPARE(last->mapToScene({last->width(), 0}).x(), 800 - 56);
    }

    void a_rail_moves_by_what_it_shows_even_clicked_twice()
    {
        const Scene scene(rail);
        const QQuickItem *arrow = scene.item(u"arrow"_s);
        scene.click(arrow);
        scene.click(arrow);
        // Three whole posters are seen at a time.
        QTRY_VERIFY(scene.item(u"poster6"_s));
        QTRY_COMPARE(scene.item(u"poster6"_s)->mapToScene({}).x(), 56);
    }

    void a_rail_builds_only_what_is_near()
    {
        const Scene scene(rail);
        const QQuickItem *list = scene.item(u"list"_s);
        QCOMPARE(list->property("count").toInt(), 500);
        QVERIFY(list->findChildren<QQuickItem *>(QRegularExpression(u"^poster\\d+$"_s)).size() < 20);
        QCOMPARE(list->height(), scene.item(u"poster0"_s)->height());
    }

    void a_rail_follows_the_keyboard()
    {
        const Scene scene(rail + uR"(PillButton { objectName: "after"; y: 500; text: "Après" })"_s);
        QVERIFY(scene.active);
        scene.press(Qt::Key_Tab);
        QVERIFY(scene.item(u"poster0"_s)->hasActiveFocus());
        for (int i = 0; i < 7; ++i)
            scene.press(Qt::Key_Right);
        const QQuickItem *reached = scene.item(u"poster7"_s);
        QVERIFY(reached && reached->hasActiveFocus());
        // Brought whole between the margins.
        QTRY_VERIFY(reached->mapToScene({reached->width(), 0}).x() <= 800 - 56);
        QVERIFY(reached->mapToScene({}).x() >= 56);
        scene.press(Qt::Key_Return);
        QCOMPARE(scene.item(u"rail"_s)->property("chosen").toInt(), 7);
        scene.press(Qt::Key_Left);
        QVERIFY(scene.item(u"poster6"_s)->hasActiveFocus());
        // One stop, whatever it holds.
        scene.press(Qt::Key_Tab);
        QVERIFY(scene.item(u"after"_s)->hasActiveFocus());
        scene.press(Qt::Key_Backtab);
        QVERIFY(scene.item(u"poster6"_s)->hasActiveFocus());
    }

    void after_the_arrow_the_keyboard_starts_from_what_is_seen()
    {
        const Scene scene(rail);
        QVERIFY(scene.active);
        scene.click(scene.item(u"arrow"_s));
        QTRY_COMPARE(scene.item(u"list"_s)->property("currentIndex").toInt(), 3);
        // The row stays where the arrow left it.
        QTest::qWait(300);
        QCOMPARE(scene.item(u"poster3"_s)->mapToScene({}).x(), 56);
        scene.press(Qt::Key_Tab);
        QVERIFY(scene.item(u"poster3"_s)->hasActiveFocus());
        scene.press(Qt::Key_Right);
        scene.press(Qt::Key_Return);
        QCOMPARE(scene.item(u"rail"_s)->property("chosen").toInt(), 4);
    }

    void after_a_drag_too_and_either_way()
    {
        const Scene scene(rail);
        QQuickItem *list = scene.item(u"list"_s);
        const auto drag = [&scene](int from, int to) {
            QTest::mousePress(scene.window.get(), Qt::LeftButton, {}, {from, 220});
            for (int step = 1; step <= 10; ++step)
                QTest::mouseMove(scene.window.get(), {from + (to - from) * step / 10, 220}, 20);
            // Held still: it is let go of, not thrown.
            QTest::qWait(200);
            QTest::mouseRelease(scene.window.get(), Qt::LeftButton, {}, {to, 220});
        };
        const auto seenWhole = [&scene, list] {
            const auto *current = list->property("currentItem").value<QQuickItem *>();
            const double x = current->mapToScene({}).x();
            return !list->property("moving").toBool() && x >= 56 && x + current->width() <= 744;
        };
        drag(700, 100);
        QVERIFY(list->property("contentX").toDouble() > 300);
        QTRY_VERIFY(seenWhole());
        QVERIFY(list->property("currentIndex").toInt() >= 3);
        const double there = list->property("contentX").toDouble();
        QTest::qWait(300);
        QCOMPARE(list->property("contentX").toDouble(), there);
        drag(100, 700);
        QTRY_VERIFY(seenWhole());
        QVERIFY(list->property("currentIndex").toInt() <= 2);
    }

    void a_rail_given_other_items_keeps_its_place()
    {
        const Scene scene(uR"(
            Rail {
                objectName: "rail"
                width: parent.width
                title: "Reprendre"
                pictureHeight: Theme.posterHeight
                model: "abcdefghij".split("").map(id => ({ id: id }))
                delegate: Poster {
                    required property var modelData
                    title: modelData.id
                }
            }
        )"_s);
        QVERIFY(scene.active);
        QQuickItem *rail = scene.item(u"rail"_s);
        QQuickItem *list = scene.item(u"list"_s);
        const auto give = [rail](const QString &ids) {
            QVariantList items;
            for (const QChar id : ids)
                items.append(QVariantMap{{u"id"_s, QString(id)}});
            rail->setProperty("model", items);
        };
        scene.click(scene.item(u"arrow"_s));
        QTRY_COMPARE(list->property("currentIndex").toInt(), 3);
        scene.press(Qt::Key_Tab);
        const double there = list->property("contentX").toDouble();

        // One more at the end: nothing moves.
        give(u"abcdefghijk"_s);
        QCOMPARE(list->property("count").toInt(), 11);
        QCOMPARE(list->property("contentX").toDouble(), there);
        QVERIFY(list->property("currentItem").value<QQuickItem *>()->hasActiveFocus());

        // The current one is now the first, and is followed there.
        give(u"dabcefghij"_s);
        QCOMPARE(list->property("currentIndex").toInt(), 0);
        const auto *current = list->property("currentItem").value<QQuickItem *>();
        QTRY_COMPARE(current->mapToScene({}).x(), 56);

        // Gone: the one in its place.
        give(u"abc"_s);
        QCOMPARE(list->property("currentIndex").toInt(), 0);
    }

    void an_empty_rail_takes_no_room()
    {
        const Scene scene(QString(rail).replace(u"500"_s, u"0"_s));
        QVERIFY(!scene.item(u"rail"_s));
        QVERIFY(!scene.item(u"Ajouts récents"_s));
    }
};

int main(int argc, char *argv[])
{
    if (qEnvironmentVariableIsEmpty("DISPLAY") && qEnvironmentVariableIsEmpty("WAYLAND_DISPLAY"))
        qputenv("QT_QPA_PLATFORM", "offscreen");
    QQuickWindow::setGraphicsApi(QSGRendererInterface::OpenGL);
    QGuiApplication app(argc, argv);
    PartsTest test;
    return QTest::qExec(&test, argc, argv);
}

#include "parts_test.moc"
