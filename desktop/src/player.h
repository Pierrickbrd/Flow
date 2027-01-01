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
    Q_PROPERTY(bool waiting READ waiting NOTIFY waitingChanged)
    Q_PROPERTY(bool served READ served NOTIFY filesChanged)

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

    // Whether playback stands still until more of the video arrives.
    bool waiting() const { return m_stalled || m_seeking; }
    // Whether what plays comes from a server.
    bool served() const { return m_served; }

    // Shared with the renderer: whichever of the two is destroyed last ends mpv.
    std::shared_ptr<mpv_handle> handle() const { return m_mpv; }

    // Files and folders; a folder gives its videos, its subfolders' included, sorted by path.
    // Flow keeps the list and hands mpv one file at a time.
    Q_INVOKABLE void open(const QStringList &paths);
    // One video of a server, under the title to show, left at `startAt` seconds: it resumes a
    // little before. `seenFrom` is where its end credits start, 0 when unknown.
    Q_INVOKABLE void stream(const QUrl &url, const QString &title, double startAt = 0,
                            double seenFrom = 0);
    // Whether what plays is still before the place it was left at: nothing new to keep yet.
    Q_INVOKABLE bool catchingUp() const;
    // Nothing plays any more, and nothing is left to play.
    Q_INVOKABLE void stop();
    Q_INVOKABLE void play(int index);
    // For a renderer built anew, which has no picture of what plays: loads it again, a served video
    // from where it stands.
    Q_INVOKABLE void replay();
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
    void waitingChanged();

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
    void setWaiting(bool stalled, bool seeking);
    void setTimes(double position, double duration);
    void setError(const QString &error);

    std::shared_ptr<mpv_handle> m_mpv;
    double m_position = 0;
    double m_duration = 0;
    bool m_paused = false;
    // Short of data, and on the way to where a jump goes: mpv says one or the other.
    bool m_stalled = false;
    bool m_seeking = false;
    QString m_error;
    // What info() says, as mpv last announced it.
    QHash<QByteArray, QString> m_facts;
    QStringList m_paths;
    QStringList m_files;
    int m_current = -1;
    bool m_served = false;
    // Where a served video starts, then where it was last seen.
    double m_startAt = 0;
    // What stream() was asked to start at, until the file that came says whether it can.
    double m_asked = 0;
    double m_seenFrom = 0;
    // Where it was left, until playback has come back to it.
    double m_kept = 0;
    Stage m_stage = Stage::None;
    // Numbers each loading, and the observation of its times. 0 and 1 are for what belongs to none.
    uint64_t m_request = 2;
};
