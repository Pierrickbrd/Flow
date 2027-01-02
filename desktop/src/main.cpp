#include "images.h"

#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQuickWindow>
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

    // mpv draws with OpenGL: the scene it is drawn into has to be OpenGL too.
    QQuickWindow::setGraphicsApi(QSGRendererInterface::OpenGL);
    QGuiApplication app(argc, argv);
    QGuiApplication::setApplicationName(u"Flow"_s);
    QGuiApplication::setApplicationVersion(QStringLiteral(FLOW_VERSION));
    QGuiApplication::setDesktopFileName(u"flow"_s);

    QStringList paths = QGuiApplication::arguments().mid(1);
    paths.removeIf([](const QString &argument) { return argument.startsWith(u"--"_s); });

    ImageAccessFactory images;
    QQmlApplicationEngine engine;
    engine.setNetworkAccessManagerFactory(&images);
    engine.setInitialProperties({{u"paths"_s, paths}});
    engine.load(QUrl(u"qrc:/qt/qml/Flow/Main.qml"_s));
    if (engine.rootObjects().isEmpty())
        return 1; // GCOVR_EXCL_LINE: the QML is built in

    if (QGuiApplication::arguments().contains(u"--check-startup"_s))
        return 0;
    return QGuiApplication::exec(); // GCOVR_EXCL_LINE: held by opens.sh
}
