#include "pages.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkProxy>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace {

// Whether this is a list of nothing but that: what a screen goes through without looking.
bool isListOf(const QJsonValue &value, QJsonValue::Type type)
{
    const QJsonArray entries = value.toArray();
    return value.isArray()
        && std::all_of(entries.begin(), entries.end(),
                       [type](const QJsonValue &entry) { return entry.type() == type; });
}

// Whether the answer has the lists its page shows.
bool isAnswerOf(const QString &path, const QJsonObject &answer)
{
    const auto lists = [&answer](std::initializer_list<QStringView> names, QJsonValue::Type type) {
        return std::ranges::all_of(
            names, [&](QStringView name) { return isListOf(answer.value(name), type); });
    };
    if (path == u"/home"_s)
        return lists({u"featured", u"resume", u"next", u"recent"}, QJsonValue::Object);
    if (path == u"/works"_s)
        return lists({u"works"}, QJsonValue::Object)
            && (!answer.contains(u"files"_s) || lists({u"files"}, QJsonValue::Object));
    if (path == u"/works/filters"_s)
        return lists({u"genres"}, QJsonValue::String) && lists({u"years"}, QJsonValue::Double);
    if (path == u"/search"_s)
        return lists({u"results"}, QJsonValue::Object);
    const QJsonArray seasons = answer.value(u"seasons"_s).toArray();
    return path == u"/works/"_s + answer.value(u"id"_s).toString()
        && lists({u"seasons", u"cast"}, QJsonValue::Object)
        && lists({u"genres", u"creators"}, QJsonValue::String)
        && std::all_of(seasons.begin(), seasons.end(), [](const QJsonValue &season) {
               return isListOf(season.toObject().value(u"episodes"_s), QJsonValue::Object);
           });
}

int statusOf(const QNetworkReply &reply)
{
    return reply.attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
}

QString unknown()
{
    return ServerPage::tr("Ce titre n’est pas dans la bibliothèque.");
}

QString unreadable()
{
    return ServerPage::tr("La réponse du serveur est illisible.");
}

// What is asked, without what is empty: all of them.
Server::Query given(const Server::Query &query)
{
    Server::Query kept = query;
    kept.removeIf([](const auto &item) { return item.second.isEmpty(); });
    return kept;
}

} // namespace

ServerPage::ServerPage(QObject *parent, std::chrono::milliseconds timeout)
    : QObject(parent), m_timeout(timeout), m_server(Server::address())
{
    if (m_server.isEmpty())
        m_error = Server::badAddress();
    // The server is on this network: a proxy would only see what is asked of it.
    m_network.setProxy(QNetworkProxy::NoProxy);
}

void ServerPage::home(const QString &category)
{
    ask(u"/home"_s, {{u"category"_s, category}});
}

void ServerPage::filters(const QString &category)
{
    ask(u"/works/filters"_s, {{u"category"_s, category}});
}

void ServerPage::works(const QVariantMap &asked)
{
    Server::Query query;
    for (const QString &name :
         {u"category"_s, u"genre"_s, u"year"_s, u"unseen"_s, u"sort"_s, u"q"_s})
        query.append({name, asked.value(name).toString()});
    ask(u"/works"_s, query);
}

void ServerPage::work(const QString &id)
{
    if (Server::isWork(id))
        return ask(u"/works/"_s + id);
    clear();
    if (!m_server.isEmpty())
        show({}, unknown());
}

void ServerPage::search(const QString &type, const QString &title)
{
    ask(u"/search"_s, {{u"type"_s, type}, {u"q"_s, title}});
}

void ServerPage::correct(const QString &video, const QString &work)
{
    if (m_server.isEmpty())
        return;
    if (!Server::isIdentifier(video) || (!work.isEmpty() && !Server::isWork(work)))
        return show(m_answer, unknown());
    QNetworkRequest request = Server::request(m_server, u"/videos/%1/work"_s.arg(video));
    request.setHeader(QNetworkRequest::ContentTypeHeader, u"application/json"_s);
    const QJsonValue told = work.isEmpty() ? QJsonValue() : QJsonValue(work);
    follow(m_network.put(request, QJsonDocument(QJsonObject{{u"work"_s, told}}).toJson()),
           &ServerPage::kept);
}

void ServerPage::reload()
{
    if (!m_asked.url().isEmpty())
        follow(m_network.get(m_asked), &ServerPage::read);
}

void ServerPage::clear()
{
    if (m_server.isEmpty())
        return;
    m_asked = {};
    m_subject.clear();
    show({}, {});
}

// A category or a type comes first in `query`: with the path, it says which page this is.
void ServerPage::ask(const QString &path, const Server::Query &query)
{
    if (m_server.isEmpty())
        return;
    m_asked = Server::request(m_server, path, given(query));
    const QString subject = path + u'?' + (query.isEmpty() ? QString() : query.first().second);
    const bool gone = subject != m_subject && !m_answer.isEmpty();
    m_subject = subject;
    if (gone)
        m_answer.clear();
    follow(m_network.get(m_asked), &ServerPage::read);
    // Once all is set: what listens may ask for something else.
    if (gone)
        emit answerChanged();
}

// Waits for this reply in place of the one before.
void ServerPage::follow(QNetworkReply *reply, void (ServerPage::*then)())
{
    Server::drop(m_reply, this);
    m_reply = reply;
    Server::bound(reply, Server::maxAnswer, m_timeout);
    connect(reply, &QNetworkReply::finished, this, then);
    m_error.clear();
    emit errorChanged();
    emit loadingChanged();
}

void ServerPage::read()
{
    const QString path = m_asked.url().path();
    QJsonObject answer;
    QString failed = Server::failureOf(
        *m_reply, answer,
        path == u"/search"_s ? tr("La recherche est impossible pour l’instant : %1")
                             : tr("Le serveur ne peut pas lire sa bibliothèque : %1"));
    // No longer there: nothing of it is to be played.
    if (statusOf(*m_reply) == 404 && Server::isWork(path.section(u'/', -1)))
        return show({}, unknown());
    if (failed.isEmpty() && !isAnswerOf(path, answer))
        failed = unreadable();
    show(failed.isEmpty() ? answer.toVariantMap() : m_answer, failed);
}

void ServerPage::kept()
{
    QJsonObject answer;
    QString failed = Server::failureOf(*m_reply, answer,
                                       tr("La correction n’a pas été gardée : %1"));
    const bool done = statusOf(*m_reply) == 204 && m_reply->error() == QNetworkReply::NoError;
    if (done)
        failed.clear();
    else if (statusOf(*m_reply) == 404)
        failed = unknown();
    else if (failed.isEmpty())
        failed = unreadable();
    show(m_answer, failed);
    if (done)
        emit corrected();
}

// Ends what was under way on this.
void ServerPage::show(const QVariantMap &answer, const QString &error)
{
    Server::drop(m_reply, this);
    // Said only of a change: the lists on the screen would lose their place.
    const bool changed = m_answer != answer;
    m_answer = answer;
    m_error = error;
    if (changed)
        emit answerChanged();
    emit errorChanged();
    emit loadingChanged();
}
