#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QTextStream>

using namespace Qt::StringLiterals;

int main(int argc, char **argv)
{
    // Answered before Qt asks for a display: a package is checked on machines that have none.
    for (int i = 1; i < argc; ++i) {
        if (qstrcmp(argv[i], "--version") == 0) {
            QTextStream(stdout) << u"flow-desktop "_s << QStringLiteral(FLOW_VERSION) << u'\n';
            return 0;
        }
    }

    QGuiApplication app(argc, argv);
    QGuiApplication::setApplicationName(u"Flow"_s);
    QGuiApplication::setApplicationVersion(QStringLiteral(FLOW_VERSION));
    QGuiApplication::setDesktopFileName(u"flow"_s);

    QQmlApplicationEngine engine;
    engine.load(QUrl(u"qrc:/qt/qml/Flow/Main.qml"_s));
    if (engine.rootObjects().isEmpty())
        return 1;

    if (QGuiApplication::arguments().contains(u"--check-startup"_s))
        return 0;
    return QGuiApplication::exec();
}
