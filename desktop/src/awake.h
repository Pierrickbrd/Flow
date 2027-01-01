#pragma once

#include <QObject>
#include <QtQml/qqmlregistration.h>

#include <optional>

// Asks the desktop not to blank or lock the screen while `on`: mpv inside another window cannot.
// A desktop without that service is left as it is, and one that loses the application forgets.
class Awake : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(bool on READ on WRITE setOn NOTIFY onChanged)

public:
    using QObject::QObject;

    bool on() const { return m_on; }
    void setOn(bool on);

signals:
    void onChanged();

private:
    void ask();
    void release();

    bool m_on = false;
    bool m_asking = false;
    // What the desktop gave for the request it holds.
    std::optional<uint> m_cookie;
};
