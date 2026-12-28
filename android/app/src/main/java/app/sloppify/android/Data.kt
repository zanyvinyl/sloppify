package app.sloppify.android

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.util.LruCache
import android.util.Size
import androidx.compose.runtime.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.util.UUID
import java.util.zip.ZipInputStream

data class Track(
    val id: String,
    val title: String,
    val artist: String,
    val album: String,
    val trackNo: Int,
    val duration: Long,
    val uri: String,
    val added: Long = 0,
    val disc: Int = 1,
    /** where the file is, from the top of the storage; empty for songs of the server */
    val path: String = "",
) {
    val remote get() = id.startsWith("server:")
}

data class Playlist(val id: String, val name: String, val tracks: List<String>, val image: String?)

/** what was playing when the app was last used: ids, the place in them, and the list they came from */
data class Session(val queue: List<String>, val source: List<String>, val at: Int, val position: Long, val shuffle: Boolean, val repeat: Int)

data class Colors(
    val accent: Int = 0xFF9262,
    val background: Int = 0x0F0F0F,
    val surface: Int = 0x1A1A1A,
    val text: Int = 0xFFFFFF,
    val muted: Int = 0xB3B3B3,
    val rounding: Float = 6f,
)

/** what became of a playlist file: `missing` are the songs that are not in the library */
data class Imported(val names: List<String>, val found: Int, val total: Int, val missing: List<String>)

object Net {
    fun get(url: String, password: String? = null): ByteArray? = fetch(url, password).second

    /** the server's answer (0 when it could not be reached), and what it sent if that was fine */
    fun fetch(url: String, password: String? = null): Pair<Int, ByteArray?> = runCatching {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 6000
        c.readTimeout = 15000
        c.setRequestProperty("User-Agent", "sloppify/1.0.0")
        if (!password.isNullOrEmpty()) c.setRequestProperty("Authorization", "Bearer $password")
        try {
            val code = c.responseCode
            code to if (code == 200) c.inputStream.use { it.readBytes() } else null
        } finally {
            c.disconnect()
        }
    }.getOrDefault(0 to null)
}

/** Everything that is kept between launches, and the two places songs come from. */
object Library {
    private lateinit var app: Context
    private var ready = false

    var local by mutableStateOf(listOf<Track>())
        private set
    var remote by mutableStateOf(listOf<Track>())
        private set
    var playlists by mutableStateOf(listOf<Playlist>())
        private set

    /** the playlists of the desktop app, while connected to it */
    var shared by mutableStateOf(listOf<Playlist>())
        private set
    var liked by mutableStateOf(listOf<String>())
        private set
    var colors by mutableStateOf(Colors())
        private set
    var server by mutableStateOf("")
    var password by mutableStateOf("")
    var lockLyrics by mutableStateOf(true)
    var status by mutableStateOf("")
    var sort by mutableStateOf("title")
        private set

    /** the first look for songs on the phone, and on the server, is over */
    var scanned by mutableStateOf(false)
        private set
    var asked by mutableStateOf(false)
        private set

    /** worked out again only when one of the lists changes */
    val all by derivedStateOf { local + remote }
    private val byId by derivedStateOf { (remote + local).associateBy { it.id } }

    private val prefs get() = app.getSharedPreferences("sloppify", Context.MODE_PRIVATE)
    private val covers = object : LruCache<String, Bitmap>(24 * 1024 * 1024) {
        override fun sizeOf(key: String, value: Bitmap) = value.byteCount
    }

    val base: String
        get() {
            val s = server.trim().trimEnd('/')
            return if (s.isEmpty() || s.startsWith("http")) s else "http://$s"
        }

    fun init(context: Context) {
        if (ready) return
        app = context.applicationContext
        ready = true
        server = prefs.getString("server", "") ?: ""
        password = prefs.getString("password", "") ?: ""
        lockLyrics = prefs.getBoolean("lockLyrics", true)
        sort = prefs.getString("sort", "title") ?: "title"
        liked = strings(JSONArray(prefs.getString("liked", "[]")))
        read("playlists.json")?.let { raw ->
            val a = JSONArray(raw)
            playlists = (0 until a.length()).map { i ->
                val o = a.getJSONObject(i)
                Playlist(o.getString("id"), o.getString("name"), strings(o.getJSONArray("tracks")), o.optString("image").ifEmpty { null })
            }
        }
        read("colors.json")?.let { colors = parseColors(JSONObject(it), Colors()) }
    }

    private fun strings(a: JSONArray) = (0 until a.length()).map { a.getString(it) }
    private fun read(name: String) = File(app.filesDir, name).takeIf { it.exists() }?.readText()

    fun saveSettings() {
        prefs.edit().putString("server", server).putString("password", password).putBoolean("lockLyrics", lockLyrics).apply()
    }

    fun sortBy(by: String) {
        sort = by
        prefs.edit().putString("sort", by).apply()
    }

    fun track(id: String) = byId[id]

    /** the queue as it was, for the next launch */
    fun session(): Session? = runCatching {
        val o = JSONObject(read("session.json")!!)
        Session(strings(o.getJSONArray("queue")), strings(o.getJSONArray("source")), prefs.getInt("at", 0), prefs.getLong("position", 0), prefs.getBoolean("shuffle", false), prefs.getInt("repeat", 0))
    }.getOrNull()

    fun saveQueue(queue: List<String>, source: List<String>) {
        val text = JSONObject().put("queue", JSONArray(queue)).put("source", JSONArray(source)).toString()
        val next = File(app.filesDir, "session.new")
        next.writeText(text)
        next.renameTo(File(app.filesDir, "session.json"))
    }

    fun savePlace(at: Int, position: Long, shuffle: Boolean, repeat: Int) {
        prefs.edit().putInt("at", at).putLong("position", position).putBoolean("shuffle", shuffle).putInt("repeat", repeat).apply()
    }

    suspend fun scan() {
        val found = withContext(Dispatchers.IO) {
            val out = mutableListOf<Track>()
            val cols = arrayOf(
                MediaStore.Audio.Media._ID, MediaStore.Audio.Media.TITLE, MediaStore.Audio.Media.ARTIST,
                MediaStore.Audio.Media.ALBUM, MediaStore.Audio.Media.TRACK, MediaStore.Audio.Media.DURATION,
                MediaStore.Audio.Media.DATE_ADDED, MediaStore.Audio.Media.RELATIVE_PATH, MediaStore.Audio.Media.DISPLAY_NAME,
            )
            runCatching {
                app.contentResolver.query(
                    MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, cols,
                    "${MediaStore.Audio.Media.IS_MUSIC} != 0", null, "${MediaStore.Audio.Media.TITLE} COLLATE NOCASE",
                )?.use { c ->
                    while (c.moveToNext()) {
                        val id = c.getLong(0)
                        val artist = c.getString(2).orEmpty().let { if (it == "<unknown>") "" else it }
                        out.add(
                            Track(
                                "local:$id", c.getString(1).orEmpty(), artist, c.getString(3).orEmpty(), c.getInt(4) % 1000,
                                c.getLong(5), Uri.withAppendedPath(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, "$id").toString(), c.getLong(6),
                                discOf(c.getInt(4)), c.getString(7).orEmpty() + c.getString(8).orEmpty(),
                            ),
                        )
                    }
                }
            }
            out
        }
        local = found
        scanned = true
    }

    suspend fun connect() {
        if (base.isEmpty()) {
            asked = true
            return
        }
        status = "connecting..."
        val at = base
        val pw = password
        val (code, sent) = withContext(Dispatchers.IO) { Net.fetch("$at/api/library", pw) }
        val found = withContext(Dispatchers.IO) {
            runCatching {
                val a = JSONArray(String(sent!!))
                (0 until a.length()).map { i ->
                    val o = a.getJSONObject(i)
                    val id = o.getString("id")
                    Track(
                        "server:$id", o.optString("title"), o.optString("artist"), o.optString("album"), o.optInt("track_no"),
                        (o.optDouble("duration", 0.0) * 1000).toLong(), "$at/api/stream/$id",
                        disc = o.optInt("disc_no").coerceAtLeast(1),
                    )
                }
            }.getOrNull()
        }
        if (found == null) {
            status = when (code) {
                401 -> "wrong password"
                429 -> "too many wrong passwords: wait half a minute and try again"
                0 -> "could not reach the server (check the address, and that it is on)"
                else -> "the server sent something unexpected"
            }
        } else {
            remote = found
            status = "${found.size} songs on the server"
            // (older servers have no playlists)
            shared = withContext(Dispatchers.IO) {
                runCatching {
                    val a = JSONArray(String(Net.get("$at/api/playlists", pw)!!))
                    (0 until a.length()).map { i ->
                        val o = a.getJSONObject(i)
                        Playlist("shared:$i", o.optString("name", "playlist"), strings(o.getJSONArray("songs")).map { "server:$it" }, null)
                    }
                }.getOrDefault(emptyList())
            }
        }
        asked = true
    }

    fun disconnect() {
        remote = emptyList()
        shared = emptyList()
        status = "disconnected"
    }

    /** the picture when it is in memory already */
    fun coverNow(t: Track, side: Int): Bitmap? = covers.get("${t.id}|$side")

    /** scaled down while it is read, so a big picture never takes its full size in memory */
    private fun decode(bytes: ByteArray, side: Int): Bitmap? {
        val o = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, o)
        var sample = 1
        while (minOf(o.outWidth, o.outHeight) / (sample * 2) >= side) sample *= 2
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })
    }

    /** `side` is how large it has to be, in pixels: lists only need small ones, and many of them */
    suspend fun cover(t: Track, side: Int): Bitmap? {
        coverNow(t, side)?.let { return it }
        val at = base
        val pw = password
        val bitmap = withContext(Dispatchers.IO) {
            runCatching {
                if (t.remote) {
                    Net.get("$at/api/cover/${t.id.removePrefix("server:")}", pw)?.let { decode(it, side) }
                } else {
                    app.contentResolver.loadThumbnail(Uri.parse(t.uri), Size(side, side), null)
                }
            }.getOrNull()
        }
        if (bitmap != null) covers.put("${t.id}|$side", bitmap)
        return bitmap
    }

    fun toggleLike(id: String) {
        liked = if (id in liked) liked - id else liked + id
        prefs.edit().putString("liked", JSONArray(liked).toString()).apply()
    }

    private fun savePlaylists(next: List<Playlist>) {
        playlists = next
        val a = JSONArray()
        for (p in next) {
            a.put(JSONObject().put("id", p.id).put("name", p.name).put("tracks", JSONArray(p.tracks)).put("image", p.image ?: ""))
        }
        File(app.filesDir, "playlists.json").writeText(a.toString())
    }

    fun newPlaylist(name: String, tracks: List<String> = emptyList()) =
        savePlaylists(playlists + Playlist(UUID.randomUUID().toString(), name.ifBlank { "playlist" }, tracks, null))

    /** a playlist with the same name gets the songs it does not have yet, so a file can be imported again */
    suspend fun importPlaylists(from: Uri): Imported? {
        val songs = all
        val (lists, hits) = withContext(Dispatchers.IO) {
            runCatching {
                val name = app.contentResolver.query(from, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null }
                val bytes = app.contentResolver.openInputStream(from)!!.use { i ->
                    // (anything larger is no playlist)
                    val out = java.io.ByteArrayOutputStream()
                    val part = ByteArray(1 shl 16)
                    while (out.size() < 32 shl 20) {
                        val n = i.read(part)
                        if (n < 0) break
                        out.write(part, 0, n)
                    }
                    out.toByteArray()
                }
                val lists = Lists.read(name ?: "playlist", bytes)
                val finder = Lists.Finder(songs)
                lists to lists.map { l -> l.entries.map { finder.find(it)?.id } }
            }.getOrDefault(emptyList<ListFile>() to emptyList())
        }
        if (lists.isEmpty()) return null
        var next = playlists
        lists.forEachIndexed { i, l ->
            val ids = hits[i].filterNotNull().distinct()
            val old = next.firstOrNull { it.name == l.name }
            next = if (old == null) {
                next + Playlist(UUID.randomUUID().toString(), l.name.ifBlank { "playlist" }, ids, null)
            } else {
                next.map { if (it.id == old.id) it.copy(tracks = (it.tracks + ids).distinct()) else it }
            }
        }
        savePlaylists(next)
        val missing = lists.flatMapIndexed { i, l -> l.entries.filterIndexed { n, _ -> hits[i][n] == null }.map { it.label } }
        val total = lists.sumOf { it.entries.size }
        return Imported(lists.map { it.name }, total - missing.size, total, missing)
    }

    suspend fun exportPlaylist(name: String, songs: List<Track>, to: Uri): Boolean = withContext(Dispatchers.IO) {
        runCatching { app.contentResolver.openOutputStream(to, "wt")!!.use { it.write(Lists.write(name, songs).toByteArray()) } }.isSuccess
    }

    fun rename(id: String, name: String) {
        if (name.isNotBlank()) savePlaylists(playlists.map { if (it.id == id) it.copy(name = name.trim()) else it })
    }

    fun addTo(id: String, track: String) =
        savePlaylists(playlists.map { if (it.id == id && track !in it.tracks) it.copy(tracks = it.tracks + track) else it })

    fun removeFrom(id: String, track: String) =
        savePlaylists(playlists.map { if (it.id == id) it.copy(tracks = it.tracks - track) else it })

    fun delete(id: String) {
        setImage(id, null)
        savePlaylists(playlists.filter { it.id != id })
    }

    /** the chosen file is copied as it is, so a gif goes on moving */
    fun setImage(id: String, from: Uri?) {
        val old = playlists.firstOrNull { it.id == id }?.image
        var file: String? = null
        if (from != null) {
            file = "playlist_" + UUID.randomUUID()
            val copied = runCatching {
                app.contentResolver.openInputStream(from)!!.use { i -> File(app.filesDir, file).outputStream().use { i.copyTo(it) } }
            }.isSuccess
            if (!copied) return
        }
        old?.let { File(app.filesDir, it).delete() }
        savePlaylists(playlists.map { if (it.id == id) it.copy(image = file) else it })
    }

    private fun parseColors(p: JSONObject, d: Colors): Colors {
        fun rgb(key: String, fallback: Int): Int {
            val a = p.optJSONArray(key) ?: return fallback
            return if (a.length() == 3) (a.getInt(0) shl 16) or (a.getInt(1) shl 8) or a.getInt(2) else fallback
        }
        return Colors(
            rgb("accent", d.accent), rgb("background", d.background), rgb("surface", d.surface), rgb("text", d.text),
            rgb("muted", d.muted), p.optDouble("rounding", d.rounding.toDouble()).toFloat(),
        )
    }

    /** colours and corner rounding from a desktop .zcfg profile */
    fun importTheme(from: Uri): String = runCatching {
        var json: String? = null
        ZipInputStream(app.contentResolver.openInputStream(from)!!).use { zip ->
            while (json == null) {
                val e = zip.nextEntry ?: break
                if (e.name == "profile.json") json = String(zip.readBytes())
            }
        }
        val o = JSONObject(json!!)
        colors = parseColors(o, Colors())
        File(app.filesDir, "colors.json").writeText(o.toString())
        "theme imported"
    }.getOrElse { "not a sloppify profile" }

    fun resetTheme() {
        File(app.filesDir, "colors.json").delete()
        colors = Colors()
    }
}
