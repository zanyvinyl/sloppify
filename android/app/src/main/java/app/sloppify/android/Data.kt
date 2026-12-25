package app.sloppify.android

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.provider.MediaStore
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
) {
    val remote get() = id.startsWith("server:")
}

data class Playlist(val id: String, val name: String, val tracks: List<String>, val image: String?)

data class Colors(
    val accent: Int = 0xFF9262,
    val background: Int = 0x0F0F0F,
    val surface: Int = 0x1A1A1A,
    val text: Int = 0xFFFFFF,
    val muted: Int = 0xB3B3B3,
    val rounding: Float = 6f,
)

object Net {
    fun get(url: String, password: String? = null): ByteArray? = runCatching {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 6000
        c.readTimeout = 15000
        c.setRequestProperty("User-Agent", "sloppify/1.0.0")
        if (!password.isNullOrEmpty()) c.setRequestProperty("Authorization", "Bearer $password")
        try {
            if (c.responseCode == 200) c.inputStream.use { it.readBytes() } else null
        } finally {
            c.disconnect()
        }
    }.getOrNull()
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
    var liked by mutableStateOf(listOf<String>())
        private set
    var colors by mutableStateOf(Colors())
        private set
    var server by mutableStateOf("")
    var password by mutableStateOf("")
    var lockLyrics by mutableStateOf(true)
    var status by mutableStateOf("")

    val all get() = local + remote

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

    fun track(id: String) = local.firstOrNull { it.id == id } ?: remote.firstOrNull { it.id == id }

    suspend fun scan() {
        val found = withContext(Dispatchers.IO) {
            val out = mutableListOf<Track>()
            val cols = arrayOf(
                MediaStore.Audio.Media._ID, MediaStore.Audio.Media.TITLE, MediaStore.Audio.Media.ARTIST,
                MediaStore.Audio.Media.ALBUM, MediaStore.Audio.Media.TRACK, MediaStore.Audio.Media.DURATION,
                MediaStore.Audio.Media.DATE_ADDED,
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
                            ),
                        )
                    }
                }
            }
            out
        }
        local = found
    }

    suspend fun connect() {
        if (base.isEmpty()) return
        status = "connecting..."
        val at = base
        val pw = password
        val found = withContext(Dispatchers.IO) {
            runCatching {
                val a = JSONArray(String(Net.get("$at/api/library", pw)!!))
                (0 until a.length()).map { i ->
                    val o = a.getJSONObject(i)
                    val id = o.getString("id")
                    Track(
                        "server:$id", o.optString("title"), o.optString("artist"), o.optString("album"), o.optInt("track_no"),
                        (o.optDouble("duration", 0.0) * 1000).toLong(), "$at/api/stream/$id",
                    )
                }
            }.getOrNull()
        }
        if (found == null) {
            status = "could not reach the server (check the address and password)"
        } else {
            remote = found
            status = "${found.size} songs on the server"
        }
    }

    fun disconnect() {
        remote = emptyList()
        status = "disconnected"
    }

    suspend fun cover(t: Track): Bitmap? {
        covers.get(t.id)?.let { return it }
        val at = base
        val pw = password
        val bitmap = withContext(Dispatchers.IO) {
            runCatching {
                if (t.remote) {
                    Net.get("$at/api/cover/${t.id.removePrefix("server:")}", pw)?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }
                } else {
                    app.contentResolver.loadThumbnail(Uri.parse(t.uri), Size(640, 640), null)
                }
            }.getOrNull()
        }
        if (bitmap != null) covers.put(t.id, bitmap)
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
