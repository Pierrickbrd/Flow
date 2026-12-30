#include "player.h"

#include <mpv/client.h>

#include <QByteArrayList>
#include <QDirIterator>
#include <QFileInfo>
#include <QList>
#include <QStringList>

#include <clocale>

using namespace Qt::StringLiterals;

namespace {

// Marks the observations kept in Player::m_facts.
constexpr uint64_t fact = 1;

QStringList videosIn(const QString &folder)
{
    static const QStringList names = {u"*.avi"_s, u"*.hevc"_s, u"*.m2ts"_s, u"*.m4v"_s,
                                      u"*.mkv"_s, u"*.mov"_s,  u"*.mp4"_s,  u"*.ts"_s,
                                      u"*.webm"_s, u"*.wmv"_s};
    QStringList found;
    QDirIterator walk(folder, names, QDir::Files, QDirIterator::Subdirectories);
    while (walk.hasNext())
        found.append(walk.next());
    found.sort();
    return found;
}

} // namespace

Player::Player(QObject *parent) : QObject(parent)
{
    // mpv refuses to start under a locale whose decimal mark is a comma, and Qt sets the
    // user's: a French session would get no player at all.
    std::setlocale(LC_NUMERIC, "C");
    mpv_handle *mpv = mpv_create();
    // GCOVR_EXCL_START: only without memory, the locale having just been set
    if (!mpv) {
        setError(u"mpv cannot start"_s);
        return;
    }
    // GCOVR_EXCL_STOP
    // Flow plays the same way on every machine: the user's mpv.conf and scripts stay out.
    mpv_set_option_string(mpv, "config", "no");
    mpv_set_option_string(mpv, "terminal", "no");
    // A file is only ever read. mpv would otherwise run yt-dlp, and follow the addresses a list
    // of links renamed to .mkv holds.
    // shortcut: this also gives up MKV ordered chapters that live in another file; allow
    // references per trusted source if a library turns out to need them.
    mpv_set_option_string(mpv, "load-scripts", "no");
    mpv_set_option_string(mpv, "ytdl", "no");
    mpv_set_option_string(mpv, "access-references", "no");
    mpv_set_option_string(mpv, "vo", "libmpv");
    mpv_set_option_string(mpv, "hwdec", "auto-safe");
    // Off by default, and interlaced discs then show combs. "auto" is mpv 0.38's; an older one
    // refuses the word and keeps its default.
    mpv_set_option_string(mpv, "deinterlace", "auto");
    mpv_set_option_string(mpv, "keep-open", "yes");
    // GCOVR_EXCL_START: no way to make a built mpv refuse its own options
    if (const int code = mpv_initialize(mpv); code < 0) {
        setError(QString::fromUtf8(mpv_error_string(code)));
        mpv_terminate_destroy(mpv);
        return;
    }
    // GCOVR_EXCL_STOP
    m_mpv = std::shared_ptr<mpv_handle>(mpv, mpv_terminate_destroy);

    // NVIDIA's decoder turns the black of some VC-1 pictures green, and a processor decodes
    // VC-1 with room to spare: it leaves the list of what mpv hands to hardware.
    char *codecs = mpv_get_property_string(mpv, "hwdec-codecs");
    QList<QByteArray> kept = QByteArray(codecs).split(',');
    mpv_free(codecs);
    kept.removeAll("vc1");
    mpv_set_property_string(mpv, "hwdec-codecs", kept.join(',').constData());

    mpv_observe_property(mpv, 0, "time-pos", MPV_FORMAT_DOUBLE);
    mpv_observe_property(mpv, 0, "duration", MPV_FORMAT_DOUBLE);
    mpv_observe_property(mpv, 0, "pause", MPV_FORMAT_FLAG);
    mpv_observe_property(mpv, 0, "eof-reached", MPV_FORMAT_FLAG);
    // Announced by mpv, never asked for: its render API warns against waiting for mpv on a thread
    // that draws, which this one is under Qt's basic render loop.
    for (const char *name : {"video-format", "width", "height", "video-params/primaries",
                             "video-params/gamma", "hwdec-current", "deinterlace-active",
                             "audio-codec-name", "audio-params/channel-count", "aid", "sid",
                             "frame-drop-count", "mpv-version"})
        mpv_observe_property(mpv, fact, name, MPV_FORMAT_STRING);
    // Called from mpv's own thread: the events are read on ours.
    mpv_set_wakeup_callback(
        mpv,
        [](void *player) { // NOSONAR: mpv's signature
            QMetaObject::invokeMethod(static_cast<Player *>(player), &Player::readEvents,
                                      Qt::QueuedConnection);
        },
        this);
}

Player::~Player()
{
    if (!m_mpv)
        return; // GCOVR_EXCL_LINE: a player that could not start
    mpv_set_wakeup_callback(m_mpv.get(), nullptr, nullptr);
    // The renderer may hold mpv a moment longer: it must not keep playing meanwhile.
    command({u"stop"_s});
}

void Player::open(const QStringList &paths)
{
    m_paths.clear();
    for (const QString &path : paths) {
        if (QFileInfo(path).isDir())
            m_paths += videosIn(path);
        else
            m_paths.append(path);
    }
    m_files.clear();
    for (const QString &path : std::as_const(m_paths))
        m_files.append(QFileInfo(path).fileName());
    m_current = -1;
    emit filesChanged();
    emit currentChanged();
    if (m_paths.isEmpty())
        setError(tr("No video there"));
    else
        play(0);
}

void Player::play(int index)
{
    if (index < 0 || index >= m_paths.size())
        return;
    m_current = index;
    emit currentChanged();
    setError({});
    setTimes(0, 0);
    command({u"loadfile"_s, m_paths.at(index)});
    command({u"set"_s, u"pause"_s, u"no"_s});
}

void Player::step(int by)
{
    play(m_current + by);
}

void Player::nextAudio()
{
    command({u"cycle"_s, u"audio"_s});
}

void Player::nextSubtitles()
{
    command({u"cycle"_s, u"sub"_s});
}

QString Player::info() const
{
    const auto get = [this](const char *name) {
        const QString text = m_facts.value(name);
        return text.isEmpty() ? u"-"_s : text;
    };
    return QStringList{
        tr("Video: %1 %2x%3, %4 / %5")
            .arg(get("video-format"), get("width"), get("height"),
                 get("video-params/primaries"), get("video-params/gamma")),
        tr("Decoder: %1").arg(get("hwdec-current")),
        tr("Deinterlaced: %1").arg(get("deinterlace-active")),
        tr("Audio: %1, %2 channels, track %3")
            .arg(get("audio-codec-name"), get("audio-params/channel-count"),
                 get("aid")),
        tr("Subtitles: track %1").arg(get("sid")),
        tr("Dropped frames: %1").arg(get("frame-drop-count")),
        tr("Player: %1").arg(get("mpv-version")),
    }
        .join(u'\n');
}

void Player::togglePause()
{
    command({u"cycle"_s, u"pause"_s});
}

void Player::seek(double seconds)
{
    command({u"seek"_s, QString::number(seconds), u"absolute"_s});
}

void Player::skip(double seconds)
{
    command({u"seek"_s, QString::number(seconds), u"relative"_s});
}

void Player::command(const QStringList &words)
{
    if (!m_mpv)
        return; // GCOVR_EXCL_LINE: a player that could not start
    QByteArrayList bytes;
    for (const QString &word : words)
        bytes.append(word.toUtf8());
    QList<const char *> arguments;
    for (const QByteArray &word : std::as_const(bytes))
        arguments.append(word.constData());
    arguments.append(nullptr);
    mpv_command_async(m_mpv.get(), 0, arguments.data());
}

void Player::setTimes(double position, double duration)
{
    m_position = position;
    emit positionChanged();
    m_duration = duration;
    emit durationChanged();
}

void Player::setError(const QString &error)
{
    if (m_error == error)
        return;
    m_error = error;
    emit errorChanged();
}

void Player::readEvents()
{
    while (m_mpv) {
        const mpv_event *event = mpv_wait_event(m_mpv.get(), 0);
        if (event->event_id == MPV_EVENT_NONE)
            return;
        if (event->event_id == MPV_EVENT_END_FILE) {
            const auto *end = static_cast<mpv_event_end_file *>(event->data);
            if (end->reason == MPV_END_FILE_REASON_ERROR)
                setError(u"%1: %2"_s.arg(m_files.value(m_current),
                                         QString::fromUtf8(mpv_error_string(end->error))));
            continue;
        }
        if (event->event_id != MPV_EVENT_PROPERTY_CHANGE)
            continue;
        // No data means mpv has no value: a file without a duration must not keep the last one's.
        const auto *property = static_cast<mpv_event_property *>(event->data);
        if (event->reply_userdata == fact) {
            m_facts[property->name] = property->data
                ? QString::fromUtf8(*static_cast<char **>(property->data))
                : QString();
            continue;
        }
        const auto number = [property] {
            return property->data ? *static_cast<double *>(property->data) : 0.0;
        };
        const bool set = property->data && property->format == MPV_FORMAT_FLAG
            && *static_cast<int *>(property->data) != 0;
        if (qstrcmp(property->name, "time-pos") == 0) {
            m_position = number();
            emit positionChanged();
        } else if (qstrcmp(property->name, "duration") == 0) {
            m_duration = number();
            emit durationChanged();
        } else if (qstrcmp(property->name, "pause") == 0) {
            m_paused = set;
            emit pausedChanged();
        } else if (qstrcmp(property->name, "eof-reached") == 0 && set) {
            // The end of a file leads to the next; the last one stays on its last picture.
            step(1);
        }
    }
}
