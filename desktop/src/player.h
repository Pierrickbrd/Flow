#pragma once

#include <QHash>
#include <QObject>
#include <QString>
#include <QStringList>
#include <QtQml/qqmlregistration.h>

#include <memory>

struct mpv_handle;

// One libmpv instance: what is playing, where it stands, and the few orders the screen gives.
class Player : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(double position READ position NOTIFY positionChanged)
    Q_PROPERTY(double duration READ duration NOTIFY durationChanged)
    Q_PROPERTY(bool paused READ paused NOTIFY pausedChanged)
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)
    Q_PROPERTY(QStringList files READ files NOTIFY filesChanged)
    Q_PROPERTY(int current READ current NOTIFY currentChanged)

public:
    explicit Player(QObject *parent = nullptr);
    ~Player() override;

    double position() const { return m_position; }
    double duration() const { return m_duration; }
    bool paused() const { return m_paused; }
    QString error() const { return m_error; }
    // The names of what was opened, in the order they play.
    QStringList files() const { return m_files; }
    int current() const { return m_current; }

    // Shared with the renderer: whichever of the two is destroyed last ends mpv.
    std::shared_ptr<mpv_handle> handle() const { return m_mpv; }

    // Files and folders; a folder gives its videos, its subfolders' included, sorted by path.
    // Flow keeps the list and hands mpv one file at a time.
    Q_INVOKABLE void open(const QStringList &paths);
    Q_INVOKABLE void play(int index);
    Q_INVOKABLE void step(int by);
    Q_INVOKABLE void nextAudio();
    Q_INVOKABLE void nextSubtitles();
    // What mpv is doing with the file, one fact per line, as of now.
    Q_INVOKABLE QString info() const;
    Q_INVOKABLE void togglePause();
    Q_INVOKABLE void seek(double seconds);
    Q_INVOKABLE void skip(double seconds);

signals:
    void positionChanged();
    void durationChanged();
    void pausedChanged();
    void errorChanged();
    void filesChanged();
    void currentChanged();

private:
    void readEvents();
    void command(const QStringList &words);
    void setTimes(double position, double duration);
    void setError(const QString &error);

    std::shared_ptr<mpv_handle> m_mpv;
    double m_position = 0;
    double m_duration = 0;
    bool m_paused = false;
    QString m_error;
    // What info() says, as mpv last announced it.
    QHash<QByteArray, QString> m_facts;
    QStringList m_paths;
    QStringList m_files;
    int m_current = -1;
};
