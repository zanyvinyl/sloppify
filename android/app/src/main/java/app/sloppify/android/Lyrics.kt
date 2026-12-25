package app.sloppify.android

import android.content.Context
import android.net.Uri
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import java.io.File

data class Line(val at: Long, val text: String)

data class Lyrics(val lines: List<Line>, val synced: Boolean) {
    fun index(position: Long) = if (synced) lines.indexOfLast { it.at <= position + 150 } else -1

    companion object {
        private val stamp = Regex("""\[(\d+):(\d+(?:\.\d+)?)\]""")

        fun parse(text: String): Lyrics {
            val timed = mutableListOf<Line>()
            val plain = mutableListOf<Line>()
            for (raw in text.lines()) {
                val times = stamp.findAll(raw).toList()
                val words = raw.replace(Regex("""\[[^\]]*\]|<[^>]*>"""), "").trim()
                if (times.isEmpty()) {
                    if (!raw.trim().startsWith("[")) plain.add(Line(0, words))
                } else {
                    for (m in times) {
                        val at = m.groupValues[1].toLong() * 60000 + (m.groupValues[2].toDouble() * 1000).toLong()
                        timed.add(Line(at, words))
                    }
                }
            }
            return if (timed.isEmpty()) Lyrics(plain, false) else Lyrics(timed.sortedBy { it.at }, true)
        }

        suspend fun find(context: Context, t: Track): Lyrics? = withContext(Dispatchers.IO) {
            val dir = File(context.filesDir, "lyrics").apply { mkdirs() }
            val saved = File(dir, "${(t.artist + "|" + t.title + "|" + t.album).hashCode()}.lrc")
            if (saved.exists()) return@withContext parse(saved.readText())
            val url = Uri.parse("https://lrclib.net/api/search").buildUpon()
                .appendQueryParameter("track_name", t.title)
                .appendQueryParameter("artist_name", t.artist)
                .build().toString()
            val bytes = Net.get(url) ?: return@withContext null
            val found = runCatching {
                val a = JSONArray(String(bytes))
                val all = (0 until a.length()).map { a.getJSONObject(it) }
                fun pick(key: String) = all.firstOrNull { !it.isNull(key) && it.optString(key).isNotEmpty() }?.optString(key)
                pick("syncedLyrics") ?: pick("plainLyrics")
            }.getOrNull() ?: return@withContext null
            saved.writeText(found)
            parse(found)
        }
    }
}
