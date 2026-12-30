#include "player.h"

#include <mpv/client.h>

#include <QDataStream>
#include <QDir>
#include <QFile>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;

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

    QTemporaryDir m_folder;

private slots:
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
        const QString bad = m_folder.filePath(u"bad.mkv"_s);
        QFile file(bad);
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.write("not a film");
        file.close();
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
        const QString list = m_folder.filePath(u"list.mkv"_s);
        const QString silence = silentFile();
        QFile file(list);
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.write(("#EXTM3U\n" + silence + "\n").toUtf8());
        file.close();
        player.open({list});
        QTRY_VERIFY(!player.error().isEmpty());
        QCOMPARE(player.duration(), 0.0);
    }

    void the_next_tracks_are_the_ones_asked_for()
    {
        const QString film = silentFile();
        QFile subtitles(m_folder.filePath(u"silence.srt"_s));
        QVERIFY(subtitles.open(QIODevice::WriteOnly));
        subtitles.write("1\n00:00:00,000 --> 00:00:20,000\nHello\n");
        subtitles.close();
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

    void outside_the_list_nothing_moves()
    {
        Player player;
        mute(player);
        player.open({picture()});
        player.play(-1);
        player.play(1);
        QCOMPARE(player.current(), 0);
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
