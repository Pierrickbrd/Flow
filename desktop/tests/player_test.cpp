#include "player.h"

#include <mpv/client.h>

#include <QDataStream>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QScopeGuard>
#include <QSignalSpy>
#include <QTcpServer>
#include <QTcpSocket>
#include <QTemporaryDir>
#include <QTest>
#include <QUrl>

#include <functional>
#include <memory>

using namespace Qt::StringLiterals;

namespace {

// For what a loaded machine may take its time over; nothing waits that long when all is well.
constexpr int patience = 60000;

// Serves one file by ranges, as the Flow server does, and keeps the first line of each request.
class FileServer : public QTcpServer
{
public:
    explicit FileServer(const QByteArray &file) : cut(file.size()), m_file(file)
    {
        listen(QHostAddress::LocalHost);
        connect(this, &QTcpServer::newConnection, this, [this] {
            QTcpSocket *socket = nextPendingConnection();
            connect(socket, &QTcpSocket::readyRead, this, [this, socket] { answer(socket); });
        });
    }

    QUrl url(const QString &path = u"/film"_s) const
    {
        return u"http://127.0.0.1:%1%2"_s.arg(serverPort()).arg(path);
    }

    // Nothing from there on is ever sent: the connection drops instead.
    qsizetype cut;
    // Sent in place of the file when it is not empty.
    QByteArray refusal;
    QList<QByteArray> requests;

private:
    void answer(QTcpSocket *socket)
    {
        QByteArray request = socket->property("request").toByteArray() + socket->readAll();
        socket->setProperty("request", request);
        if (!request.endsWith("\r\n\r\n"))
            return;
        requests.append(request.left(request.indexOf('\r')));
        const QByteArray range = "\r\nRange: bytes=";
        const qsizetype at = request.indexOf(range) + range.size();
        const qsizetype from =
            request.contains(range) ? request.mid(at, request.indexOf('-', at) - at).toLongLong() : 0;
        if (!refusal.isEmpty()) {
            socket->write(refusal);
        } else if (from < cut) {
            socket->write("HTTP/1.1 206 Partial Content\r\nAccept-Ranges: bytes\r\n"
                          "Connection: close\r\nContent-Length: "
                          + QByteArray::number(m_file.size() - from) + "\r\nContent-Range: bytes "
                          + QByteArray::number(from) + '-' + QByteArray::number(m_file.size() - 1)
                          + '/' + QByteArray::number(m_file.size()) + "\r\n\r\n");
            socket->write(m_file.mid(from, cut - from));
        }
        socket->disconnectFromHost();
    }

    QByteArray m_file;
};

// Sees what mpv says without the player being told: its events wait, unread, as they do when the
// interface is busy.
class Witness
{
public:
    explicit Witness(const Player &player)
        : m_mpv(mpv_create_client(player.handle().get(), "witness"), mpv_destroy)
    {
        mpv_observe_property(m_mpv.get(), 0, "eof-reached", MPV_FORMAT_FLAG);
    }

    bool sees(const std::function<bool(const mpv_event &)> &wanted) const
    {
        QElapsedTimer since;
        since.start();
        while (since.elapsed() < patience) {
            if (wanted(*mpv_wait_event(m_mpv.get(), 1)))
                return true;
        }
        return false;
    }

private:
    std::unique_ptr<mpv_handle, decltype(&mpv_destroy)> m_mpv;
};

bool ended(const mpv_event &event)
{
    const auto *property = static_cast<mpv_event_property *>(event.data);
    return event.event_id == MPV_EVENT_PROPERTY_CHANGE && property->data
        && *static_cast<int *>(property->data) != 0;
}

} // namespace

// Real mpv, no screen and no sound card: what it plays is drawn by FFmpeg as it goes, so no
// media file has to live in the repository.
class PlayerTest : public QObject
{
    Q_OBJECT

private:
    static void mute(Player &player)
    {
        mpv_set_property_string(player.handle().get(), "vo", "null");
        mpv_set_property_string(player.handle().get(), "ao", "null");
    }

    static QString picture() { return u"av://lavfi:testsrc=duration=30:rate=25"_s; }

    // Seeking needs a real file, which the generated picture is not: thirty seconds of silence.
    QString silentFile()
    {
        constexpr quint32 rate = 8000, bytes = rate * 30;
        QFile file(m_folder.filePath(u"silence.wav"_s));
        if (!file.open(QIODevice::WriteOnly))
            return {};
        QDataStream out(&file);
        out.setByteOrder(QDataStream::LittleEndian);
        out.writeRawData("RIFF", 4);
        out << quint32(36 + bytes);
        out.writeRawData("WAVEfmt ", 8);
        out << quint32(16) << quint16(1) << quint16(1) << rate << rate << quint16(1) << quint16(8);
        out.writeRawData("data", 4);
        out << bytes;
        const QByteArray silence(bytes, char(128));
        out.writeRawData(silence.constData(), bytes);
        return file.fileName();
    }

    QByteArray silence()
    {
        QFile file(silentFile());
        return file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray();
    }

    QString fileHolding(const QString &name, const QByteArray &content)
    {
        QFile file(m_folder.filePath(name));
        if (!file.open(QIODevice::WriteOnly))
            return {};
        file.write(content);
        return file.fileName();
    }

    QTemporaryDir m_folder;

private slots:
    void a_server_cut_in_the_middle_is_said()
    {
        FileServer server(silence());
        server.cut = server.cut / 10;
        Player player;
        mute(player);
        // FFmpeg would try again for eleven seconds.
        const char *once[] = {"change-list", "stream-lavf-o", "append", "reconnect_delay_max=0",
                              nullptr};
        QCOMPARE(mpv_command(player.handle().get(), once), 0);
        player.stream(server.url(), u"Amélie"_s);
        QTRY_COMPARE_WITH_TIMEOUT(player.error(), u"Amélie: the connection to the server was lost"_s,
                                  patience);
        QVERIFY(player.position() > 1);
        QVERIFY(player.position() < 5);
        QCOMPARE(player.current(), 0);

        // What had arrived can still be watched, and the sentence does not stay over it.
        player.seek(1);
        QTRY_COMPARE_WITH_TIMEOUT(player.error(), QString(), patience);
    }

    void a_served_video_played_to_its_end_is_not_a_lost_one()
    {
        FileServer server(silence());
        Player player;
        mute(player);
        player.stream(server.url(), u"Amélie"_s, 29);
        const Witness witness(player);
        QTRY_VERIFY_WITH_TIMEOUT(player.duration() > 29, patience);
        QVERIFY(witness.sees(ended));
        QTRY_VERIFY_WITH_TIMEOUT(player.paused(), patience);
        QCOMPARE(player.error(), QString());
    }

    void a_video_served_over_http_plays_under_its_title()
    {
        FileServer server(silence());
        Player player;
        mute(player);
        QSignalSpy settled(&player, &Player::settledChanged);
        player.stream(server.url(), u"Amélie"_s);
        QCOMPARE(player.files(), QStringList{u"Amélie"_s});
        QCOMPARE(player.current(), 0);
        QVERIFY(!player.settled());
        QTRY_VERIFY_WITH_TIMEOUT(player.position() > 0, patience);
        QVERIFY(player.settled());
        QCOMPARE(settled.size(), 1);
        QTRY_VERIFY(player.duration() > 29);
        QCOMPARE(player.error(), QString());
        QCOMPARE(server.requests.first(), "GET /film HTTP/1.1"_ba);

        const Witness witness(player);
        player.stop();
        QVERIFY(!player.settled());
        QCOMPARE(player.files(), QStringList());
        QCOMPARE(player.current(), -1);
        QCOMPARE(player.position(), 0.0);
        QCOMPARE(player.duration(), 0.0);
        QVERIFY(witness.sees([](const mpv_event &event) { return event.event_id == MPV_EVENT_IDLE; }));
    }

    void it_can_jump_in_a_served_video()
    {
        FileServer server(silence());
        Player player;
        mute(player);
        player.stream(server.url(), u"Amélie"_s);
        QTRY_VERIFY_WITH_TIMEOUT(player.duration() > 29, patience);
        player.seek(20);
        QTRY_VERIFY_WITH_TIMEOUT(player.position() >= 19, patience);
        player.skip(-10);
        QTRY_VERIFY_WITH_TIMEOUT(player.position() < 15, patience);
        QCOMPARE(player.error(), QString());
    }

    void it_starts_where_it_is_told()
    {
        FileServer server(silence());
        Player player;
        mute(player);
        connect(&player, &Player::settledChanged, &player, [&player] {
            if (player.settled())
                QVERIFY(player.position() >= 19.9);
        });
        player.stream(server.url(), u"Amélie"_s, 20);
        QTRY_VERIFY_WITH_TIMEOUT(player.settled(), patience);
        QVERIFY(player.position() < 29);
    }

    void a_local_file_after_that_starts_at_the_beginning()
    {
        FileServer server(silence());
        Player player;
        mute(player);
        player.stream(server.url(), u"Amélie"_s, 20);
        QTRY_VERIFY_WITH_TIMEOUT(player.settled(), patience);
        player.open({silentFile()});
        QVERIFY(!player.settled());
        QTRY_VERIFY_WITH_TIMEOUT(player.settled(), patience);
        QVERIFY(player.position() < 15);
    }

    void a_server_that_refuses_is_said_with_the_title()
    {
        FileServer server({});
        server.refusal = "HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";
        Player player;
        mute(player);
        player.stream(server.url(), u"Amélie"_s);
        QTRY_VERIFY_WITH_TIMEOUT(player.error().startsWith(u"Amélie: "_s), patience);
        QVERIFY(!player.settled());
    }

    void only_http_addresses_are_streamed()
    {
        const QString file = silentFile();
        Player player;
        mute(player);
        for (const QUrl &url : {QUrl::fromLocalFile(file), QUrl(file), QUrl(u"http:///film"_s),
                                QUrl(u"av://lavfi:testsrc"_s), QUrl()}) {
            player.stream(url, u"Amélie"_s);
            QCOMPARE(player.error(), u"Amélie: not the address of a video"_s);
            QCOMPARE(player.files(), QStringList());
        }
    }

    void a_disk_that_wakes_up_has_the_time_to()
    {
        // Read back, not waited for: the server itself gives up after 60 seconds.
        Player player;
        double seconds = 0;
        mpv_get_property(player.handle().get(), "network-timeout", MPV_FORMAT_DOUBLE, &seconds);
        QCOMPARE(seconds, 65.0);
    }

    void the_proxy_of_the_environment_is_not_asked()
    {
        FileServer server(silence());
        FileServer proxy(silence());
        const QByteArray before = qgetenv("no_proxy");
        qunsetenv("no_proxy");
        qputenv("http_proxy", proxy.url({}).toEncoded());
        const auto restore = qScopeGuard([&before] {
            qunsetenv("http_proxy");
            if (!before.isEmpty())
                qputenv("no_proxy", before);
        });
        Player player;
        mute(player);
        player.stream(server.url(), u"Amélie"_s);
        QTRY_VERIFY_WITH_TIMEOUT(player.settled(), patience);
        QCOMPARE(proxy.requests, QList<QByteArray>());
        QVERIFY(!server.requests.isEmpty());
    }

    void a_served_list_of_other_files_is_not_followed_data()
    {
        QTest::addColumn<QByteArray>("list");
        QTest::newRow("m3u") << "#EXTM3U\nother.wav\n"_ba;
        QTest::newRow("hls") << "#EXTM3U\n#EXT-X-TARGETDURATION:30\n#EXTINF:30,\nother.ts\n#EXT-X-ENDLIST\n"_ba;
        QTest::newRow("ffconcat") << "ffconcat version 1.0\nfile other.wav\n"_ba;
        QTest::newRow("edl") << "# mpv EDL v0\nother.wav\n"_ba;
        QTest::newRow("sdp") << "v=0\no=- 0 0 IN IP4 127.0.0.1\ns=x\nc=IN IP4 127.0.0.1\nt=0 0\n"
                                "m=audio 5004 RTP/AVP 0\n"_ba;
    }

    void a_served_list_of_other_files_is_not_followed()
    {
        QFETCH(QByteArray, list);
        FileServer server(list);
        Player player;
        mute(player);
        player.stream(server.url(u"/film.mkv"_s), u"Amélie"_s);
        QTRY_VERIFY_WITH_TIMEOUT(!player.error().isEmpty(), patience);
        for (const QByteArray &request : std::as_const(server.requests))
            QCOMPARE(request, "GET /film.mkv HTTP/1.1"_ba);
    }

    void nothing_of_the_film_before_is_taken_for_the_next()
    {
        FileServer server(silence());
        Player player;
        mute(player);
        player.stream(server.url(), u"A"_s, 20);
        QTRY_VERIFY_WITH_TIMEOUT(player.position() > 20, patience);
        QList<double> positions;
        connect(&player, &Player::positionChanged, &player,
                [&] { positions.append(player.position()); });
        player.stream(server.url(), u"B"_s);
        QTRY_VERIFY_WITH_TIMEOUT(player.position() > 0, patience);
        for (const double position : std::as_const(positions))
            QVERIFY2(position < 15, qPrintable(QString::number(position)));
    }

    void an_error_of_the_file_before_is_not_said_of_the_next()
    {
        const QString bad = fileHolding(u"bad.mkv"_s, "not a film");
        Player player;
        mute(player);
        const Witness witness(player);
        player.open({bad, silentFile()});
        QVERIFY(witness.sees([](const mpv_event &event) { return event.event_id == MPV_EVENT_END_FILE; }));
        player.step(1);
        QTRY_VERIFY_WITH_TIMEOUT(player.position() > 0, patience);
        QCOMPARE(player.error(), QString());
    }

    void the_end_of_the_file_before_does_not_skip_the_one_chosen()
    {
        const QString film = silentFile();
        Player player;
        mute(player);
        const Witness witness(player);
        player.open({film, film, film, film});
        QTRY_VERIFY_WITH_TIMEOUT(player.duration() > 29, patience);
        player.seek(29.8);
        QVERIFY(witness.sees(ended));
        player.play(2);
        QTRY_VERIFY_WITH_TIMEOUT(player.position() > 0, patience);
        QCOMPARE(player.current(), 2);
    }

    void a_file_plays_and_tells_where_it_stands()
    {
        Player player;
        mute(player);
        player.open({picture()});
        QTRY_VERIFY(player.position() > 0);
        QCOMPARE(player.error(), QString());
    }

    void pause_holds_and_releases()
    {
        Player player;
        mute(player);
        player.open({picture()});
        QTRY_VERIFY(player.position() > 0);
        player.togglePause();
        QTRY_VERIFY(player.paused());
        player.togglePause();
        QTRY_VERIFY(!player.paused());
    }

    void it_goes_where_it_is_told()
    {
        Player player;
        mute(player);
        player.open({silentFile()});
        QTRY_VERIFY(player.duration() > 29);
        player.seek(20);
        QTRY_VERIFY(player.position() >= 19);
        player.skip(-10);
        QTRY_VERIFY(player.position() < 15);
    }

    void an_interlaced_picture_is_deinterlaced()
    {
        Player player;
        mute(player);
        player.open({u"av://lavfi:testsrc=duration=30:rate=25,setfield=tff"_s});
        QTRY_VERIFY(player.position() > 0);
        // mpv 0.38's: an older one has neither the word "auto" nor this to answer with.
        char *active = mpv_get_property_string(player.handle().get(), "deinterlace-active");
        if (!active)
            QSKIP("this mpv cannot say, nor deinterlace on its own");
        mpv_free(active);
        QTRY_VERIFY(player.info().contains(u"Deinterlaced: yes"_s));
    }

    void a_folder_gives_its_videos_and_one_steps_through_them()
    {
        QTemporaryDir folder;
        QVERIFY(QDir(folder.path()).mkdir(u"more"_s));
        const QString silence = silentFile();
        QVERIFY(QFile::copy(silence, folder.filePath(u"a.mkv"_s)));
        QVERIFY(QFile::copy(silence, folder.filePath(u"more/b.MP4"_s)));
        QVERIFY(QFile::copy(silence, folder.filePath(u"notes.txt"_s)));
        Player player;
        mute(player);
        player.open({folder.path()});
        QCOMPARE(player.files(), QStringList({u"a.mkv"_s, u"b.MP4"_s}));
        QTRY_COMPARE(player.current(), 0);
        player.step(1);
        QTRY_COMPARE(player.current(), 1);
        QTRY_VERIFY(player.info().contains(u"Audio: pcm"_s));
        player.step(1);
        player.step(-1);
        QTRY_COMPARE(player.current(), 0);
    }

    void an_empty_folder_is_said()
    {
        QTemporaryDir folder;
        Player player;
        mute(player);
        player.open({folder.path()});
        QVERIFY(!player.error().isEmpty());
    }

    void a_bad_file_in_a_list_says_so_and_is_not_skipped_past()
    {
        Player player;
        mute(player);
        const QString bad = fileHolding(u"bad.mkv"_s, "not a film");
        const QString good = silentFile();
        player.open({good, bad, good});
        QTRY_VERIFY(player.duration() > 29);
        player.step(1);
        QTRY_VERIFY(player.error().startsWith(u"bad.mkv: "_s));
        QCOMPARE(player.current(), 1);
        QCOMPARE(player.duration(), 0.0);
    }

    void the_end_of_a_file_leads_to_the_next()
    {
        Player player;
        mute(player);
        const QString silence = silentFile();
        player.open({silence, silence});
        QTRY_VERIFY(player.duration() > 29);
        player.seek(29.8);
        QTRY_COMPARE(player.current(), 1);
    }

    void a_list_of_links_dressed_as_a_film_is_not_followed()
    {
        Player player;
        mute(player);
        const QString list =
            fileHolding(u"list.mkv"_s, ("#EXTM3U\n" + silentFile() + "\n").toUtf8());
        player.open({list});
        QTRY_VERIFY(!player.error().isEmpty());
        QCOMPARE(player.duration(), 0.0);
    }

    void the_next_tracks_are_the_ones_asked_for()
    {
        const QString film = silentFile();
        fileHolding(u"silence.srt"_s, "1\n00:00:00,000 --> 00:00:20,000\nHello\n");
        Player player;
        mute(player);
        player.open({film});
        QTRY_VERIFY(player.info().contains(u"track 1"_s));
        QTRY_VERIFY(player.info().contains(u"Subtitles: track 1"_s));
        player.nextAudio();
        QTRY_VERIFY(player.info().contains(u"track no"_s));
        player.nextSubtitles();
        QTRY_VERIFY(player.info().contains(u"Subtitles: track no"_s));
    }

    void a_film_beside_a_pair_of_vobsub_files_has_their_subtitles()
    {
        const QString film = m_folder.filePath(u"disc.wav"_s);
        QVERIFY(QFile::copy(silentFile(), film));
        fileHolding(u"disc.idx"_s, "# VobSub index file, v7 (do not modify this line!)\n"
                                   "size: 720x576\nid: en, index: 0\n"
                                   "timestamp: 00:00:01:000, filepos: 000000000\n");
        // The start of a disc's stream, with no picture in it: enough for the track to be there.
        fileHolding(u"disc.sub"_s, QByteArray::fromHex("000001ba440004000401000003f8")
                                       + QByteArray(2034, '\0'));
        Player player;
        mute(player);
        player.open({film});
        QTRY_VERIFY_WITH_TIMEOUT(player.info().contains(u"Subtitles: track 1"_s), patience);
    }

    void outside_the_list_nothing_moves()
    {
        Player player;
        mute(player);
        player.open({picture()});
        player.play(-1);
        player.play(1);
        QCOMPARE(player.current(), 0);
    }

    void a_playback_stopped_from_outside_is_not_a_failure()
    {
        Player player;
        mute(player);
        player.open({silentFile()});
        QTRY_VERIFY(player.settled());
        QCOMPARE(mpv_command_string(player.handle().get(), "stop"), 0);
        QTRY_VERIFY(!player.settled());
        QCOMPARE(player.duration(), 0.0);
        QCOMPARE(player.error(), QString());
    }

    void a_file_that_is_not_there_is_said()
    {
        Player player;
        mute(player);
        player.open({u"/no/such/film.mkv"_s});
        QTRY_VERIFY(!player.error().isEmpty());
    }
};

QTEST_GUILESS_MAIN(PlayerTest)
#include "player_test.moc"
