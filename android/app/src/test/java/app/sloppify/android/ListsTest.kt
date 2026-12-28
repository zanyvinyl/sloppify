package app.sloppify.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ListsTest {
    private fun song(id: String, artist: String, title: String, album: String = "", seconds: Long = 0, path: String = "") =
        Track(id, title, artist, album, 0, seconds * 1000, "", path = path)

    @Test
    fun readsM3u() {
        val l = Lists.m3u("#EXTM3U\r\n#PLAYLIST:My mix\r\n#EXTINF:215,Daft Punk - One More Time\r\nmusic\\one.mp3\r\n\r\n#EXTINF:-1 x=\"y\",Aerodynamic\nb.mp3\n/m/03 - Moby - Porcelain.flac\nMr. Oizo - Flat Beat\n", "file")
        assertEquals("My mix", l.name)
        assertEquals(Entry("music\\one.mp3", "Daft Punk", "One More Time", "", 215), l.entries[0])
        assertEquals(listOf("One More Time", "Aerodynamic", "Porcelain", "Flat Beat"), l.entries.map { it.title })
        assertEquals("Mr. Oizo - Flat Beat", l.entries[3].label)
        assertEquals(0, l.entries[1].seconds)
        assertEquals("Beyonc\u00e9", Lists.decode("Beyonc\u00e9".toByteArray(Charsets.ISO_8859_1)))
        assertEquals("\u00e9", Lists.decode("\uFEFF\u00e9".toByteArray()))
    }

    @Test
    fun readsTheListsOfSpotifyExporters() {
        val exportify = "\"Track URI\",\"Track Name\",\"Album Name\",\"Artist Name(s)\",\"Track Duration (ms)\"\n\"spotify:track:1\",\"Say \"\"Hi\"\", Bob\",\"An\nAlbum\",\"A, B\",\"201500\"\n"
        val l = Lists.read("road_trip.csv", exportify.toByteArray())
        assertEquals(listOf(ListFile("road trip", listOf(Entry("", "A, B", "Say \"Hi\", Bob", "An\nAlbum", 201)))), l)
        // TuneMyMusic puts all playlists into one file
        val all = Lists.csv("Track name,Artist name,Album,Playlist name,Type,ISRC\r\nx,A,,one,Playlist,1\r\ny,B,,two,Playlist,2\r\nz,C,,one,Playlist,3", "all")
        assertEquals(listOf("one" to 2, "two" to 1), all.map { it.name to it.entries.size })
        assertEquals("A", Lists.csv("title;artist;album;isrc;\nx;A;B;1;\n", "s")[0].entries[0].artist)
        assertTrue(Lists.read("s.csv", "a,b\n1,2".toByteArray()).isEmpty())
        assertTrue(Lists.read("s.m3u", ByteArray(0)).isEmpty())
    }

    @Test
    fun findsSongsByName() {
        val f = Lists.Finder(
            listOf(
                song("0", "Queen", "Bohemian Rhapsody", "A Night at the Opera", 354),
                song("1", "Queen", "Bohemian Rhapsody (Live)", "Live Killers", 360),
                song("2", "Beyoncé, JAY-Z", "Crazy in Love (feat. JAY-Z)", "", 236),
                song("3", "", "Daft Punk - Digital Love", "", 300),
                song("4", "One", "Intro"),
                song("5", "Two", "Intro"),
                song("6", "Queen", "Bohemian Rhapsody", "Greatest Hits", 354),
            ),
        )
        fun hit(artist: String, title: String, album: String = "") = f.find(Entry("", artist, title, album))?.id
        assertEquals("0", hit("Queen", "Bohemian Rhapsody - Remastered 2011"))
        assertEquals("1", hit("queen", "Bohemian Rhapsody (Live)"))
        assertEquals("2", hit("Beyonce", "Crazy In Love"))
        assertEquals("3", hit("Daft Punk", "Digital Love"))
        assertEquals("5", hit("Two", "Intro"))
        assertEquals(null, hit("Three", "Intro"))
        assertEquals(null, hit("", "Intro"))
        assertEquals("6", hit("Queen", "Bohemian Rhapsody", "Greatest Hits"))
    }

    @Test
    fun whatIsWrittenCanBeReadAgain() {
        val songs = listOf(
            song("0", "Ä/B", "one\ntwo", "Al", 12, "Music/#1 hit.mp3"),
            song("server:1", "C/D", "x"),
            song("2", "E", "e", "", 3, "#2.mp3"),
        )
        val back = Lists.read("other.m3u8", Lists.write("my list", songs).toByteArray()).single()
        assertEquals("my list", back.name)
        val f = Lists.Finder(songs)
        assertEquals(listOf("0", "server:1", "2"), back.entries.map { f.find(it)?.id })
    }

    @Test
    fun songsAreListedUnderEachArtist() {
        val songs = listOf("Kanye West", "Kanye West/Pharrell", "Kanye West, Rihanna", "Tyler, The Creator", "AC/DC", "X; Y", "Kanye West/Kanye West", "")
            .mapIndexed { i, a -> song("$i", a, "t$i") }
        val by = artistsOf(songs).mapValues { (_, s) -> s.joinToString("") { it.id } }
        assertEquals(mapOf("Kanye West" to "0126", "Pharrell" to "1", "Rihanna" to "2", "Tyler, The Creator" to "3", "AC/DC" to "4", "X" to "5", "Y" to "5"), by)
    }

    @Test
    fun discsComeInOrder() {
        assertEquals(listOf(1, 1, 2, 12), listOf(0, 7, 2003, 12001).map { discOf(it) })
    }
}
