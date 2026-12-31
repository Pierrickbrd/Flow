#pragma once

#include <QHash>
#include <QObject>
#include <QString>
#include <QStringList>
#include <QUrl>
#include <QtQml/qqmlregistration.h>

#include <memory>

struct mpv_event;
struct mpv_handle;

// One libmpv instance: what is playing, where it stands, and the few orders the screen gives.
// One object for QML: each property needs its getter and its signal, more methods than the rule allows.
class Player : public QObject // NOSONAR
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(double position READ position NOTIFY positionChanged)
    Q_PROPERTY(double duration READ duration NOTIFY durationChanged)
    Q_PROPERTY(bool paused READ paused NOTIFY pausedChanged)
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)
    Q_PROPERTY(QStringList files READ files NOTIFY filesChanged)
    Q_PROPERTY(int current READ current NOTIFY currentChanged)
    Q_PROPERTY(bool settled READ settled NOTIFY settledChanged)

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

    // Whether the position and the duration are those of what was last asked for: false from the
    // asking until it plays.
    bool settled() const { return m_stage == Stage::Settled; }

    // Shared with the renderer: whichever of the two is destroyed last ends mpv.
    std::shared_ptr<mpv_handle> handle() const { return m_mpv; }

    // Files and folders; a folder gives its videos, its subfolders' included, sorted by path.
    // Flow keeps the list and hands mpv one file at a time.
    Q_INVOKABLE void open(const QStringList &paths);
    // One video of a server, under the title to show, from `startAt` seconds.
    Q_INVOKABLE void stream(const QUrl &url, const QString &title, double startAt = 0);
    // Nothing plays any more, and nothing is left to play.
    Q_INVOKABLE void stop();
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
    void settledChanged();

private:
    // How far the file last asked for has come. What mpv says before Started is about another.
    enum class Stage { None, Answered, Started, Playing, Settled };

    void readEvents();
    void readFileEvent(const mpv_event &event);
    void readProperty(const mpv_event &event);
    void command(const QStringList &words, uint64_t reply = 0);
    void forget();
    void observeTimes();
    void setStage(Stage stage);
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
    bool m_served = false;
    double m_startAt = 0;
    Stage m_stage = Stage::None;
    // Numbers each loading, and the observation of its times. 0 and 1 are for what belongs to none.
    uint64_t m_request = 2;
};
