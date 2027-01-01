#include "catalogue.h"
#include "seen.h"

#include <QCollator>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkProxy>
#include <QNetworkReply>
#include <QRegularExpression>
#include <QTimer>

#include <algorithm>
#include <cmath>
#include <ctime>
#include <tuple>
#include <utility>

using namespace Qt::StringLiterals;

namespace {

constexpr qint64 maxAnswer = 8 * 1024 * 1024;
// A position is answered with nothing, or a sentence.
constexpr qint64 maxTaken = 4 * 1024;

// FIRST_KEPT of server/src/store.rs: the server's own rule.
constexpr double firstKept = 30;

// Empty unless the whole address is a scheme, a host and at most a port.
QUrl serverFrom(const QString &address)
{
    QUrl url(address, QUrl::StrictMode);
    if (const bool accepted = (url.scheme() == u"http"_s || url.scheme() == u"https"_s)
        && !url.host().isEmpty() && url.userInfo().isEmpty()
        && (url.path().isEmpty() || url.path() == u"/"_s) && !url.hasQuery() && !url.hasFragment();
        !accepted)
        return {};
    url.setPath(QString());
    return url;
}

// The server's own words go into mpv: nothing but its identifiers may reach an address.
bool isIdentifier(const QString &id)
{
    static const QRegularExpression shape(QRegularExpression::anchoredPattern(u"[0-9a-f]{16}"_s));
    return shape.match(id).hasMatch();
}

QNetworkRequest requestFor(QUrl url, const QString &path)
{
    url.setPath(path);
    QNetworkRequest request(url);
    // A redirect would let whatever answers here send the application elsewhere.
    request.setAttribute(QNetworkRequest::RedirectPolicyAttribute,
                         QNetworkRequest::ManualRedirectPolicy);
    // As sent: the limit counts the bytes held, which a compressed answer would not.
    request.setRawHeader("Accept-Encoding", "identity");
    return request;
}

// Gives a request up past `most` bytes, or past its time: for the whole answer, as a transfer
// timeout starts again at every byte. Says which in the reply, before it finishes.
void bound(QNetworkReply *reply, qint64 most, std::chrono::milliseconds time)
{
    // Without it Qt takes in all that is sent while this thread is busy. Above the limit, so
    // that passing it is seen.
    reply->setReadBufferSize(2 * most);
    QObject::connect(reply, &QNetworkReply::readyRead, reply, [reply, most] {
        if (reply->bytesAvailable() > most) {
            reply->setProperty("tooBig", true);
            reply->abort();
        }
    });
    QTimer::singleShot(time, reply, [reply] {
        reply->setProperty("late", true);
        reply->abort();
    });
}

// Milliseconds since the machine started: counts the time it slept, and no change of its clock.
qint64 sinceBoot()
{
    timespec now{};
    // No clock of std::chrono counts suspend: steady_clock is CLOCK_MONOTONIC.
    clock_gettime(CLOCK_BOOTTIME, &now); // NOSONAR
    return qint64(now.tv_sec) * 1000 + now.tv_nsec / 1'000'000;
}

// Notes where a video was left as the server would: past its marker or its share, it is seen.
void note(QVariantMap &progress, const QString &id, double position, double duration,
          double credits)
{
    if (position <= seenPast(duration, credits))
        progress.insert(id, QVariantMap{{u"position"_s, position}, {u"duration"_s, duration}});
    else
        progress.remove(id);
}

// A line of the list: what it shows, and where it goes.
struct Line {
    // Of the film or of the series, else the file's name.
    QString title;
    int season = 0;
    int episode = 0;
    QString shown;
};

// A video as its name was recognised; its file name when it was not, or not in the types said.
Line lineOf(const QJsonObject &video, const QString &name)
{
    const QString kind = video.value(u"kind"_s).toString();
    const QString title = video.value(u"title"_s).toString();
    if (kind == u"film"_s) {
        const int year = video.value(u"year"_s).toInt(-1);
        if (!title.isEmpty() && year >= 0) {
            // A local: gcovr reads the condition as never taken with the string made in the braces.
            const QString shown = u"%1 (%2)"_s.arg(title, QString::number(year));
            return {title, 0, 0, shown};
        }
    } else if (kind == u"episode"_s) {
        const QString series = video.value(u"series"_s).toString();
        const int season = video.value(u"season"_s).toInt(-1);
        const int episode = video.value(u"episode"_s).toInt(-1);
        if (!series.isEmpty() && season >= 0 && episode >= 0) {
            QString numbers = QString::number(episode);
            if (const int last = video.value(u"lastEpisode"_s).toInt(-1); last > episode)
                numbers += (season == 0 ? u"-%1"_s : u"-E%1"_s).arg(last);
            QStringList parts{series,
                              season == 0 ? Catalogue::tr("Hors série %1").arg(numbers)
                                          : Catalogue::tr("S%1 E%2").arg(QString::number(season),
                                                                          numbers)};
            if (!title.isEmpty())
                parts.append(title);
            return {series, season, episode, parts.join(u" · "_s)};
        }
    }
    return {name, 0, 0, name};
}

// Without its accents: the collator would keep "Lumerin" apart from "Lumérin". Only the accents of
// alphabets: the mark that tells one kana from another is not one.
QString unaccented(const QString &title)
{
    QString bare = title.normalized(QString::NormalizationForm_D);
    bare.removeIf([](QChar c) { return c.unicode() >= 0x0300 && c.unicode() <= 0x036F; });
    return bare;
}

// By title as the locale sorts, case and accents aside and numbers by their value, then season and episode.
void sort(QList<std::pair<Line, QVariantMap>> &lines)
{
    QCollator collator;
    collator.setCaseSensitivity(Qt::CaseInsensitive);
    collator.setNumericMode(true);
    std::ranges::stable_sort(lines, [&collator](const auto &left, const auto &right) {
        const Line &a = left.first;
        const Line &b = right.first;
        if (const int titles = collator.compare(a.title, b.title); titles != 0)
            return titles < 0;
        if (std::tie(a.season, a.episode) != std::tie(b.season, b.episode))
            return std::tie(a.season, a.episode) < std::tie(b.season, b.episode);
        return collator.compare(a.shown, b.shown) < 0;
    });
}

// Why the list did not come, in words for the screen; empty when it did, and then `answer` is
// what it said.
QString failureOf(QNetworkReply &reply, QJsonObject &answer)
{
    if (const bool tooBig = reply.property("tooBig").toBool();
        tooBig || reply.property("late").toBool())
        return tooBig ? Catalogue::tr("La réponse du serveur est trop grosse.")
                      : Catalogue::tr("Le serveur n’a pas répondu à temps.");
    const int status = reply.attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
    if (status == 403)
        return Catalogue::tr("Le serveur a refusé la demande : il répond à localhost ou à une "
                             "adresse IP, pas à un autre nom.");
    const QNetworkReply::NetworkError failure = reply.error();
    const QString cause = reply.errorString();
    answer = QJsonDocument::fromJson(reply.readAll()).object();
    if (status != 0 && status != 200) {
        // Cut: it goes on the screen.
        QString said = answer.value(u"error"_s).toString().left(300);
        if (!said.isEmpty() && said.back().isHighSurrogate())
            said.chop(1);
        if (said.isEmpty())
            return Catalogue::tr("Le serveur a répondu %1.").arg(status);
        // The server's sentence names the file: the media folder is not what is wrong.
        if (said.contains(u"flow.db"_s))
            return Catalogue::tr("La base de progression du serveur est illisible : mettez de "
                                 "côté flow.db, dans son dossier de données, et redémarrez-le.");
        return status == 503 ? Catalogue::tr("Le serveur ne peut pas lire ses vidéos : %1").arg(said)
                             : said;
    }
    if (failure != QNetworkReply::NoError)
        return Catalogue::tr("Le serveur est injoignable : %1").arg(cause);
    return {};
}

} // namespace

Catalogue::Catalogue(QObject *parent, std::chrono::milliseconds timeout)
    : QObject(parent), m_timeout(timeout)
{
    const QString address = qEnvironmentVariable("FLOW_SERVER");
    m_server = serverFrom(address.isEmpty() ? u"http://127.0.0.1:8482"_s : address);
    if (m_server.isEmpty())
        m_error = tr("FLOW_SERVER doit être http:// ou https://, un hôte et au plus un port.");
    // The server is on this network: a proxy would only see what is asked of it.
    m_network.setProxy(QNetworkProxy::NoProxy);
}

void Catalogue::reload()
{
    if (m_server.isEmpty())
        return;
    m_quiet = false;
    ask();
    if (!m_error.isEmpty()) {
        m_error.clear();
        emit errorChanged();
    }
}

void Catalogue::refresh()
{
    if (m_server.isEmpty())
        return;
    // A list being loaded aloud is not to be turned into one that fails without a word.
    m_stale = !m_reply || m_quiet;
    send();
}

void Catalogue::keep(const QString &id, double position, double duration)
{
    if (m_server.isEmpty() || !isIdentifier(id) || !std::isfinite(position)
        || !std::isfinite(duration))
        return;
    // mpv can pass the end by a little, which the server refuses.
    const double at = qMin(position, duration);
    // Under the first seconds the server writes nothing, and a load or a failure leaves a zero.
    if (at < firstKept)
        return;
    // As the server will have it: a video chosen again may not wait for the list.
    const QVariantMap before = m_progress;
    note(m_progress, id, at, duration, seenFrom(id));
    if (m_progress != before)
        emit progressChanged();
    // A list being read again may not know this position yet: asked anew once it has left.
    if (m_reply && m_quiet) {
        drop();
        m_stale = true;
        emit loadingChanged();
    }
    m_waiting.insert(id, {at, duration, sinceBoot()});
    m_refused.remove(id);
    if (m_put)
        return;
    // Not send(): what was answered 503 would be tried again every few seconds while a video
    // plays, and ahead of this one when the window closes.
    next();
    emit sendingChanged();
}

void Catalogue::send()
{
    if (m_put)
        return;
    m_waiting.insert(m_refused);
    m_refused.clear();
    next();
}

// Sends what waits, one request after the other, then asks for the list if it is wanted.
// A position the server could not take waits for the next order: nothing is tried in a loop.
void Catalogue::next()
{
    if (m_waiting.isEmpty()) {
        if (m_stale) {
            m_stale = false;
            m_quiet = true;
            ask();
        }
        return;
    }
    const QString id = m_waiting.begin().key();
    const Told told = m_waiting.take(id);
    QJsonObject body{{u"position"_s, told.position}, {u"duration"_s, told.duration}};
    // Said of one a failure held back: the server keeps what was read after it. One that only
    // waited its turn is fresh.
    if (const qint64 age = (sinceBoot() - told.read) / 1000;
        told.read <= m_failed && age > 0)
        body.insert(u"age"_s, age);
    QNetworkRequest request = requestFor(m_server, u"/videos/%1/progress"_s.arg(id));
    request.setHeader(QNetworkRequest::ContentTypeHeader, u"application/json"_s);
    m_put = m_network.put(request, QJsonDocument(body).toJson(QJsonDocument::Compact));
    // A server that never ends its answer must not hold the positions that follow.
    bound(m_put, maxTaken, m_timeout);
    // shortcut: what waits is held in memory, and lost if the application closes while the
    // server is away; keep it on disk if that has to be borne.
    connect(m_put, &QNetworkReply::finished, this, [this, id, told] { sent(id, told); });
}

void Catalogue::sent(const QString &id, const Told &told)
{
    const QNetworkReply::NetworkError failure = m_put->error();
    const int status = m_put->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
    m_put->deleteLater();
    m_put = nullptr;
    // A 4xx would be refused again, and the list says what the server has instead.
    if (failure == QNetworkReply::NoError || (status >= 400 && status < 500)) {
        m_resent = false;
        next();
    } else if (status == 503) {
        // The disk of this video is away, or its folder was emptied, and that may last: the
        // others and the list do not wait for it.
        m_resent = false;
        m_failed = sinceBoot();
        if (!m_waiting.contains(id))
            m_refused.insert(id, told);
        next();
    } else {
        if (!m_waiting.contains(id))
            m_waiting.insert(id, told);
        m_failed = sinceBoot();
        // A list read now would put the older position back.
        m_stale = false;
        // An idle connection closed by the server as this left on it: once more, and at once,
        // for the window may be waiting to close.
        if (failure == QNetworkReply::RemoteHostClosedError && !std::exchange(m_resent, true))
            next();
    }
    if (!m_put)
        emit sendingChanged();
}

void Catalogue::ask()
{
    drop();
    QNetworkRequest request = requestFor(m_server, u"/videos"_s);
    m_reply = m_network.get(request);
    bound(m_reply, maxAnswer, m_timeout);
    connect(m_reply, &QNetworkReply::finished, this, &Catalogue::read);
    emit loadingChanged();
}

QUrl Catalogue::fileUrl(const QString &id) const
{
    if (m_server.isEmpty() || !isIdentifier(id))
        return {};
    QUrl url = m_server;
    url.setPath(u"/videos/%1/file"_s.arg(id));
    return url;
}

void Catalogue::read()
{
    QJsonObject answer;
    const QString failed = failureOf(*m_reply, answer);
    drop();
    if (!failed.isEmpty())
        return finish({}, {}, failed);
    const QJsonValue listed = answer.value(u"videos"_s);
    if (!listed.isArray())
        return finish({}, {}, tr("La réponse du serveur est illisible."));

    QList<std::pair<Line, QVariantMap>> lines;
    QVariantMap progress;
    QHash<QString, double> seen;
    const QJsonArray entries = listed.toArray();
    // Branches left out below: gcovr cannot read a range-for over a QJsonArray.
    for (const QJsonValue &entry : entries) { // GCOVR_EXCL_BR_LINE
        const QJsonObject video = entry.toObject();
        const QString id = video.value(u"id"_s).toString();
        const QJsonValue name = video.value(u"name"_s);
        if (!isIdentifier(id) || !name.isString())
            continue;
        Line line = lineOf(video, name.toString());
        line.title = unaccented(line.title);
        lines.append({line, QVariantMap{{u"id"_s, id},
                                        {u"name"_s, line.shown},
                                        {u"folder"_s, video.value(u"folder"_s).toString()}}});
        if (const double from = video.value(u"seenFrom"_s).toDouble(); from > 0)
            seen.insert(id, from);
        // Apart from the videos: a new position must not make the list anew.
        const QJsonObject kept = video.value(u"progress"_s).toObject();
        const double position = kept.value(u"position"_s).toDouble();
        const double duration = kept.value(u"duration"_s).toDouble();
        if (position > 0 && position < duration)
            progress.insert(id, QVariantMap{{u"position"_s, position}, {u"duration"_s, duration}});
    }
    sort(lines);
    QVariantList videos;
    for (const auto &[line, video] : std::as_const(lines))
        videos.append(video);
    QStringList skipped;
    const QJsonArray folders = answer.value(u"skipped"_s).toArray();
    for (const QJsonValue &folder : folders) { // GCOVR_EXCL_BR_LINE
        if (folder.isString())
            skipped.append(folder.toString());
    }
    m_seenFrom = seen;
    // The server has an older one, or none, of those it could not take.
    for (auto told = m_refused.cbegin(); told != m_refused.cend(); ++told)
        note(progress, told.key(), told->position, told->duration, seenFrom(told.key()));
    if (m_progress != progress) {
        m_progress = progress;
        emit progressChanged();
    }
    finish(videos, skipped, QString());
}

// Gives up the request under way, if any: nothing more is heard of it.
void Catalogue::drop()
{
    if (!m_reply)
        return;
    m_reply->disconnect(this);
    m_reply->abort();
    m_reply->deleteLater();
    m_reply = nullptr;
}

void Catalogue::finish(const QVariantList &videos, const QStringList &skipped, const QString &error)
{
    if (m_quiet && !error.isEmpty()) {
        emit loadingChanged();
        return;
    }
    // Said only of a change: the list on the screen would lose its place.
    if (m_videos != videos || m_skipped != skipped) {
        m_videos = videos;
        m_skipped = skipped;
        emit videosChanged();
    }
    m_error = error;
    emit errorChanged();
    emit loadingChanged();
}
