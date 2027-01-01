#include "player.h"
#include "seen.h"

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

// A served video that ends this many seconds before its duration was cut, as tracks do not all end
// together: one whose tracks all end earlier still reads as lost, and a cut closer to the end, or
// in a video of no known duration, reads as the end.
constexpr double cutMargin = 10;

// A video resumes this many seconds before where it was left, to pick up the thread again.
constexpr double runUp = 5;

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
        setError(u"mpv ne peut pas démarrer"_s);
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
    // That option leaves out some of FFmpeg's own formats, lists of files (ffconcat) and of network
    // addresses (SDP) among them, whatever the name of the file: they get no network. Files stay,
    // for the .sub that goes with an .idx; a list on the disk may so open those beside it.
    mpv_set_option_string(mpv, "demuxer-lavf-o", "protocol_whitelist=file");
    // The server is on this network: the proxy of the environment would only see what is played.
    // Empty and not absent: FFmpeg then does not look for one.
    // shortcut: FFmpeg knows max_redirects from 8.1 on, an older one ignores it and follows a
    // redirection; settled once the oldest FFmpeg supported is 8.1.
    mpv_set_option_string(mpv, "stream-lavf-o", "http_proxy=,max_redirects=0");
    // mpv accepts any certificate by default.
    mpv_set_option_string(mpv, "tls-verify", "yes");
    // The server may take 60 seconds to open a file on a disk that wakes up.
    mpv_set_option_string(mpv, "network-timeout", "65");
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

    mpv_observe_property(mpv, 0, "pause", MPV_FORMAT_FLAG);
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
    stop();
    for (const QString &path : paths) {
        if (QFileInfo(path).isDir())
            m_paths += videosIn(path);
        else
            m_paths.append(path);
    }
    for (const QString &path : std::as_const(m_paths))
        m_files.append(QFileInfo(path).fileName());
    emit filesChanged();
    if (m_paths.isEmpty())
        setError(tr("Aucune vidéo à cet endroit"));
    else
        play(0);
}

void Player::stream(const QUrl &url, const QString &title, double startAt, double seenFrom)
{
    stop();
    // mpv opens much more than http: files, devices, pictures it makes up.
    if ((url.scheme() != u"http"_s && url.scheme() != u"https"_s) || url.host().isEmpty()) {
        setError(tr("%1 : ce n’est pas l’adresse d’une vidéo").arg(title));
        return;
    }
    m_paths.append(url.toString(QUrl::FullyEncoded));
    m_files.append(title);
    m_served = true;
    m_startAt = qMax(0.0, startAt - runUp);
    m_asked = startAt;
    m_seenFrom = seenFrom;
    m_kept = startAt;
    emit filesChanged();
    play(0);
}

bool Player::catchingUp() const
{
    // A second of margin: a jump can land a little before where it was sent.
    return m_position < m_kept && m_position >= m_kept - runUp - 1;
}

void Player::stop()
{
    m_paths.clear();
    m_files.clear();
    m_current = -1;
    m_served = false;
    m_startAt = 0;
    m_asked = 0;
    m_seenFrom = 0;
    m_kept = 0;
    emit filesChanged();
    emit currentChanged();
    setError({});
    forget();
    command({u"stop"_s});
}

void Player::play(int index)
{
    if (index < 0 || index >= m_paths.size())
        return;
    m_current = index;
    emit currentChanged();
    setError({});
    forget();
    // Not an option of loadfile: where it takes them changed in mpv 0.38.
    command({u"set"_s, u"start"_s, m_startAt > 0 ? QString::number(m_startAt, 'f', 3) : u"none"_s});
    command({u"loadfile"_s, m_paths.at(index)}, m_request);
    command({u"set"_s, u"pause"_s, u"no"_s});
}

void Player::replay()
{
    // After an error the pause is mpv's, at the end of what had arrived: nobody asked for it.
    const bool paused = m_paused && m_error.isEmpty();
    play(m_current);
    if (paused)
        togglePause();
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
        tr("Vidéo : %1 %2x%3, %4 / %5")
            .arg(get("video-format"), get("width"), get("height"),
                 get("video-params/primaries"), get("video-params/gamma")),
        tr("Décodeur : %1").arg(get("hwdec-current")),
        tr("Désentrelacé : %1").arg(get("deinterlace-active")),
        tr("Audio : %1, %2 canaux, piste %3")
            .arg(get("audio-codec-name"), get("audio-params/channel-count"),
                 get("aid")),
        tr("Sous-titres : piste %1").arg(get("sid")),
        tr("Images perdues : %1").arg(get("frame-drop-count")),
        tr("Lecteur : %1").arg(get("mpv-version")),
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

void Player::command(const QStringList &words, uint64_t reply)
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
    mpv_command_async(m_mpv.get(), reply, arguments.data());
}

// What mpv still has to say is about the file before. An observation that is undone says nothing
// more, not even what it had ready.
void Player::forget()
{
    // GCOVR_EXCL_START: a player that could not start
    if (!m_mpv)
        return;
    // GCOVR_EXCL_STOP
    mpv_unobserve_property(m_mpv.get(), m_request);
    ++m_request;
    setStage(Stage::None);
    setWaiting(false, false);
    setTimes(0, 0);
}

// mpv gives the value of a property anew to each observation, and only its changes afterwards:
// one per file leaves nothing of the file before, and misses no duration that is the same.
void Player::observeTimes()
{
    mpv_observe_property(m_mpv.get(), m_request, "duration", MPV_FORMAT_DOUBLE);
    mpv_observe_property(m_mpv.get(), m_request, "time-pos", MPV_FORMAT_DOUBLE);
    mpv_observe_property(m_mpv.get(), m_request, "eof-reached", MPV_FORMAT_FLAG);
    mpv_observe_property(m_mpv.get(), m_request, "paused-for-cache", MPV_FORMAT_FLAG);
    mpv_observe_property(m_mpv.get(), m_request, "seeking", MPV_FORMAT_FLAG);
}

void Player::setStage(Stage stage)
{
    const bool before = settled();
    m_stage = stage;
    if (settled() != before)
        emit settledChanged();
}

void Player::setWaiting(bool stalled, bool seeking)
{
    const bool before = waiting();
    m_stalled = stalled;
    m_seeking = seeking;
    if (waiting() != before)
        emit waitingChanged();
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
        if (event->event_id == MPV_EVENT_PROPERTY_CHANGE)
            readProperty(*event);
        else
            readFileEvent(*event);
    }
}

void Player::readFileEvent(const mpv_event &event)
{
    using enum Stage;
    if (event.event_id == MPV_EVENT_COMMAND_REPLY && event.reply_userdata == m_request) {
        m_stage = Answered;
    } else if (event.event_id == MPV_EVENT_START_FILE && m_stage == Answered) {
        m_stage = Started;
    } else if (event.event_id == MPV_EVENT_PLAYBACK_RESTART && m_stage == Started) {
        m_stage = Playing;
        observeTimes();
    } else if (event.event_id == MPV_EVENT_END_FILE && m_stage >= Started) {
        const auto *end = static_cast<mpv_event_end_file *>(event.data);
        forget();
        if (end->reason != MPV_END_FILE_REASON_ERROR)
            return;
        // mpv's "loading failed" says nothing to anyone.
        const QString why = m_served && end->error == MPV_ERROR_LOADING_FAILED
            ? tr("le serveur ne l’envoie pas : il est arrêté, ou le fichier n’est plus là")
            : tr("lecture impossible (%1)").arg(QString::fromUtf8(mpv_error_string(end->error)));
        setError(u"%1 : %2"_s.arg(m_files.value(m_current), why));
    }
}

void Player::readProperty(const mpv_event &event)
{
    // No data means mpv has no value: a file without a duration must not keep the last one's.
    const auto *property = static_cast<mpv_event_property *>(event.data);
    if (event.reply_userdata == fact) {
        m_facts[property->name] = property->data
            ? QString::fromUtf8(*static_cast<char **>(property->data))
            : QString();
        return;
    }
    const auto number = [property] {
        return property->data ? *static_cast<double *>(property->data) : 0.0;
    };
    const bool set = property->data && property->format == MPV_FORMAT_FLAG
        && *static_cast<int *>(property->data) != 0;
    if (qstrcmp(property->name, "pause") == 0) {
        m_paused = set;
        emit pausedChanged();
    } else if (qstrcmp(property->name, "duration") == 0) {
        m_duration = number();
        // Loaded again from the beginning, before anything is said of where it stands.
        // The server offers no position past that: one that is belongs to a longer file, replaced
        // since under the same name.
        if (m_duration > 0 && m_asked > seenPast(m_duration, m_seenFrom)) {
            m_asked = 0;
            m_startAt = 0;
            m_kept = 0;
            play(m_current);
            return;
        }
        emit durationChanged();
    } else if (qstrcmp(property->name, "time-pos") == 0) {
        m_position = number();
        // For replay(): a video without sound ends with its renderer, and its position with it.
        if (m_served && property->data)
            m_startAt = m_position;
        m_asked = 0;
        if (m_position >= m_kept)
            m_kept = 0;
        // Said once the position is there to read.
        setStage(Stage::Settled);
        emit positionChanged();
    } else if (qstrcmp(property->name, "paused-for-cache") == 0) {
        setWaiting(set, m_seeking);
    } else if (qstrcmp(property->name, "seeking") == 0) {
        setWaiting(m_stalled, set);
    } else if (!set) {
        // Playing again, from what had arrived before the cut.
        setError({});
    } else if (m_served && m_position < m_duration - cutMargin) {
        // mpv takes a connection that drops for the end of the file.
        setError(tr("%1 : la connexion au serveur est perdue").arg(m_files.value(m_current)));
    } else {
        // The end of a file leads to the next; the last one stays on its last picture.
        step(1);
    }
}
