package app.sloppify.android

/**
 * Playlist files, read the same way as in the desktop app: .m3u / .m3u8, and the .csv lists that Exportify and
 * TuneMyMusic make out of Spotify and other playlists. Those only name the songs, so they are looked up in the library.
 * (Nothing in here needs Android, so it can be tested on any computer.)
 */
data class Entry(val path: String = "", val artist: String = "", val title: String = "", val album: String = "", val seconds: Int = 0) {
    val label: String
        get() = when {
            title.isEmpty() -> path.substringAfterLast('/').substringAfterLast('\\')
            artist.isEmpty() -> title
            else -> "$artist - $title"
        }
}

data class ListFile(val name: String, val entries: List<Entry>)

object Lists {
    /** `file` is the name with its extension; a .csv can have several playlists in it */
    fun read(file: String, bytes: ByteArray): List<ListFile> {
        val text = decode(bytes)
        val stem = file.substringBeforeLast('.')
        val csv = file.endsWith(".csv", true) || (!file.contains(".m3u", true) && !text.startsWith("#EXTM3U") && text.lineSequence().first().count { it == ',' || it == ';' } > 1)
        return (if (csv) csv(text, stem.replace('_', ' ').trim()) else listOf(m3u(text, stem))).filter { it.entries.isNotEmpty() }
    }

    /** old .m3u files are not in UTF-8 but nearly always in the western encoding */
    fun decode(b: ByteArray): String = when {
        b.size > 1 && b[0] == 0xFF.toByte() && b[1] == 0xFE.toByte() -> String(b, 2, b.size - 2, Charsets.UTF_16LE)
        b.size > 1 && b[0] == 0xFE.toByte() && b[1] == 0xFF.toByte() -> String(b, 2, b.size - 2, Charsets.UTF_16BE)
        else -> runCatching { Charsets.UTF_8.newDecoder().decode(java.nio.ByteBuffer.wrap(b)).toString().removePrefix("\uFEFF") }
            .getOrElse { String(b, Charsets.ISO_8859_1) }
    }

    private fun names(s: String): Pair<String, String> {
        val a = s.substringBefore(" - ", "").trim()
        val t = s.substringAfter(" - ", "").trim()
        return if (a.isEmpty() || t.isEmpty()) "" to s.trim() else a to t
    }

    private fun stem(path: String): String {
        val n = path.substringAfterLast('/').substringAfterLast('\\')
        val ext = n.substringAfterLast('.', "")
        return if (ext.length in 2..4 && ext.all { it.isLetterOrDigit() }) n.substringBeforeLast('.') else n
    }

    fun m3u(text: String, name: String): ListFile {
        var title = name
        var next = Entry()
        val out = mutableListOf<Entry>()
        for (line in text.lineSequence().map { it.trim() }.filter { it.isNotEmpty() }) {
            if (line.startsWith("#EXTINF:")) {
                val info = line.removePrefix("#EXTINF:")
                val (artist, song) = names(info.substringAfter(',', ""))
                val seconds = info.substringBefore(',').trim().substringBefore(' ').toDoubleOrNull() ?: 0.0
                next = next.copy(artist = artist, title = song, seconds = seconds.toInt().coerceAtLeast(0))
            } else if (line.startsWith("#PLAYLIST:")) {
                title = line.removePrefix("#PLAYLIST:").trim().ifEmpty { title }
            } else if (line.startsWith("#EXTALB:")) {
                next = next.copy(album = line.removePrefix("#EXTALB:").trim())
            } else if (!line.startsWith("#")) {
                var e = next.copy(path = line)
                next = Entry()
                if (e.title.isEmpty()) {
                    // ("03 - Artist - Title")
                    val (artist, song) = names(stem(line).replace(Regex("^\\d{1,3} - "), ""))
                    e = e.copy(artist = artist, title = song)
                }
                out.add(e)
            }
        }
        return ListFile(title, out)
    }

    /** the rows of a .csv; fields in quotes can have separators and line breaks in them */
    private fun rows(text: String): List<List<String>> {
        val head = text.lineSequence().first()
        val sep = listOf(',', ';', '\t').maxByOrNull { s -> head.count { it == s } } ?: ','
        val out = mutableListOf<List<String>>()
        var row = mutableListOf<String>()
        val field = StringBuilder()
        var quoted = false
        var i = 0
        fun cell() {
            row.add(field.toString())
            field.clear()
        }
        while (i < text.length) {
            val c = text[i]
            when {
                quoted && c == '"' && text.getOrNull(i + 1) == '"' -> {
                    field.append('"')
                    i++
                }
                quoted && c == '"' -> quoted = false
                quoted -> field.append(c)
                c == '"' && field.isEmpty() -> quoted = true
                c == sep -> cell()
                c == '\n' -> {
                    cell()
                    out.add(row)
                    row = mutableListOf()
                }
                c != '\r' -> field.append(c)
            }
            i++
        }
        if (field.isNotEmpty() || row.isNotEmpty()) {
            cell()
            out.add(row)
        }
        return out
    }

    fun csv(text: String, name: String): List<ListFile> {
        val rows = rows(text)
        val head = rows.firstOrNull().orEmpty().map { norm(it) }
        fun column(vararg names: String) = names.firstNotNullOfOrNull { n -> head.indexOf(n).takeIf { it >= 0 } }
        val title = column("trackname", "title", "track", "song", "songname", "name") ?: return emptyList()
        val artist = column("artistnames", "artistname", "artist", "artists", "trackartist")
        val album = column("albumname", "album", "albumtitle")
        val ms = column("trackdurationms", "durationms")
        val list = column("playlistname", "playlist")
        val out = LinkedHashMap<String, MutableList<Entry>>()
        for (r in rows.drop(1)) {
            fun get(c: Int?) = c?.let { r.getOrNull(it) }?.trim().orEmpty()
            if (get(title).isEmpty()) continue
            out.getOrPut(get(list).ifEmpty { name }) { mutableListOf() }
                .add(Entry("", get(artist), get(title), get(album), ((get(ms).toLongOrNull() ?: 0) / 1000).toInt()))
        }
        return out.map { ListFile(it.key, it.value) }
    }

    fun write(name: String, songs: List<Track>): String {
        fun line(s: String) = s.replace('\n', ' ').replace('\r', ' ')
        val out = StringBuilder("#EXTM3U\n#PLAYLIST:${line(name)}\n")
        for (t in songs) {
            out.append("#EXTINF:${t.duration / 1000},${line(t.artist)} - ${line(t.title)}\n")
            if (t.album.isNotEmpty()) out.append("#EXTALB:${line(t.album)}\n")
            // a song of the server has no file here: its names are what other players can go by
            val path = t.path.ifEmpty { "${t.artist} - ${t.title}".replace('/', '_') + ".mp3" }
            out.append(line(if (path.startsWith("#")) "./$path" else path)).append('\n')
        }
        return out.toString()
    }

    private fun norm(s: String) = s.lowercase().filter { it.isLetterOrDigit() }

    /** letters only, accents gone */
    private fun simple(s: String): String {
        val plain = java.text.Normalizer.normalize(s.trim().lowercase().replace("&", " and ").removePrefix("the "), java.text.Normalizer.Form.NFD)
        return norm(plain.replace(Regex("\\p{Mn}"), "").replace('ø', 'o').replace('ł', 'l').replace("ß", "s"))
    }

    private val brackets = Regex("[(\\[][^)\\]]*(official|video|lyric|audio|remaster|explicit|visualizer|feat|ft\\.|with )[^)\\]]*[)\\]]")
    private val ending = Regex(" - [^-]*(remaster|single version|album version|original mix|feat|with ).*$")
    private val guest = Regex(" (feat\\.|ft\\.|featuring) .*$")

    /** "Song (feat. Someone)", "Song - Remastered 2011" and "Song" are the same */
    private fun titleKey(s: String): String {
        val k = simple(s.lowercase().replace(brackets, "").replace(ending, "").replace(guest, ""))
        return k.ifEmpty { s.trim().lowercase() }
    }

    private val between = Regex(" feat\\. | ft\\. | featuring | & | x | and |[;/,]")
    private fun people(s: String) = s.lowercase().split(between).map { simple(it) }.filter { it.isNotEmpty() }.toSet()
    private fun nobody(s: String) = norm(s) in setOf("", "unknown", "unknownartist", "variousartists")
    private fun sameArtist(a: String, b: String) = simple(a) == simple(b) || people(a).any { it in people(b) }

    class Finder(songs: List<Track>) {
        private val files = songs.filter { it.path.isNotEmpty() }.groupBy { it.path.substringAfterLast('/').lowercase() }
        private val titles = HashMap<String, MutableList<Track>>()

        init {
            for (t in songs) {
                titles.getOrPut(titleKey(t.title)) { mutableListOf() }.add(t)
                // a file without tags has "Artist - Title" as its title
                val (artist, title) = names(t.title)
                if (nobody(t.artist) && artist.isNotEmpty()) titles.getOrPut(titleKey(title)) { mutableListOf() }.add(t)
            }
        }

        fun find(e: Entry): Track? {
            if (e.path.isNotEmpty() && "://" !in e.path) {
                val t = files[e.path.replace('\\', '/').substringAfterLast('/').lowercase()]?.singleOrNull()
                // ("01.mp3" says nothing, so the title has to fit as well)
                if (t != null && (titleKey(t.title) == titleKey(e.title) || stem(e.path).count { it.isLetter() } > 5)) return t
            }
            if (e.title.isEmpty()) return null
            fun who(t: Track) = if (nobody(t.artist)) names(t.title).first else t.artist
            val hits = titles[titleKey(e.title)].orEmpty().filter { nobody(e.artist) || sameArtist(who(it), e.artist) }
            // with no artist to go by, a title that several people have is a guess
            if (nobody(e.artist) && hits.any { !sameArtist(who(it), who(hits[0])) }) return null
            return hits.maxByOrNull { t ->
                (if (simple(t.title) == simple(e.title)) 4 else 0) +
                    (if (e.album.isNotEmpty() && simple(t.album) == simple(e.album)) 2 else 0) +
                    (if (e.seconds > 0 && kotlin.math.abs(t.duration / 1000 - e.seconds) <= 3) 1 else 0)
            }
        }
    }
}

/**
 * Who each song belongs to on the artists page: a song by several artists is listed under all of them. "A, B" may be
 * two artists or one name with a comma ("Tyler, The Creator"), so it is only taken apart where one of the parts has
 * songs of its own.
 */
fun artistsOf(songs: List<Track>): Map<String, List<Track>> {
    val slashed = "AC/DC"
    val names = songs.map { t ->
        t.artist.replace(slashed, "AC\u0001DC", true).split('/', ';').map { it.trim().replace('\u0001', '/') }.filter { it.isNotEmpty() }
    }
    val known = names.flatten().filter { ", " !in it }.toSet()
    val out = LinkedHashMap<String, MutableList<Track>>()
    songs.forEachIndexed { i, t ->
        val own = names[i].flatMap { n ->
            val parts = n.split(", ").map { it.trim() }.filter { it.isNotEmpty() }
            if (parts.size > 1 && parts.any { it in known }) parts else listOf(n)
        }
        for (n in own.distinct()) out.getOrPut(n) { mutableListOf() }.add(t)
    }
    return out
}

/** Android writes the disc into the track number: 2003 is the third song of the second disc */
fun discOf(track: Int) = (track / 1000).coerceAtLeast(1)
