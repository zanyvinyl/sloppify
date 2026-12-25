package app.sloppify.android

import android.content.ComponentName
import android.content.Context
import android.net.Uri
import androidx.compose.runtime.*
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.MoreExecutors
import kotlinx.coroutines.*

/** The app's side of the player: the queue, and what the screens show. */
object Playing {
    private var controller: MediaController? = null
    private var connecting = false
    private val scope = MainScope()
    private var context: Context? = null
    private var source = listOf<Track>()
    private val known = HashMap<String, Track>()
    private var lyricsJob: Job? = null
    private var shownLine = ""

    var current by mutableStateOf<Track?>(null)
        private set
    var playing by mutableStateOf(false)
        private set
    var position by mutableStateOf(0L)
        private set
    var duration by mutableStateOf(0L)
        private set
    var shuffle by mutableStateOf(false)
        private set
    var repeatMode by mutableStateOf(Player.REPEAT_MODE_OFF)
        private set
    var queue by mutableStateOf(listOf<Track>())
        private set
    var lyrics by mutableStateOf<Lyrics?>(null)
        private set

    fun connect(c: Context) {
        if (connecting) return
        connecting = true
        context = c.applicationContext
        val token = SessionToken(c.applicationContext, ComponentName(c, PlaybackService::class.java))
        val future = MediaController.Builder(c.applicationContext, token).buildAsync()
        future.addListener({
            val p = runCatching { future.get() }.getOrNull()
            if (p == null) {
                connecting = false
            } else {
                controller = p
                p.addListener(object : Player.Listener {
                    override fun onEvents(player: Player, events: Player.Events) = refresh()
                })
                refresh()
                scope.launch {
                    while (isActive) {
                        tick()
                        delay(200)
                    }
                }
            }
        }, MoreExecutors.directExecutor())
    }

    private fun refresh() {
        val p = controller ?: return
        playing = p.isPlaying
        repeatMode = p.repeatMode
        duration = p.duration.coerceAtLeast(0)
        position = p.currentPosition
        val now = p.currentMediaItem?.let { known[it.mediaId] }
        if (now?.id != current?.id) {
            current = now
            lyrics = null
            shownLine = ""
            lyricsJob?.cancel()
            val c = context
            if (now != null && c != null) lyricsJob = scope.launch { lyrics = Lyrics.find(c, now) }
        }
        queue = (p.currentMediaItemIndex + 1 until p.mediaItemCount).mapNotNull { known[p.getMediaItemAt(it).mediaId] }
    }

    private fun tick() {
        val p = controller ?: return
        position = p.currentPosition
        val t = current ?: return
        val l = lyrics
        val i = l?.index(position) ?: -1
        val line = if (Library.lockLyrics && i >= 0) l!!.lines[i].text else ""
        if (line != shownLine) {
            shownLine = line
            // the sung line takes the artist's place in the system's player
            val at = p.currentMediaItemIndex
            val old = p.currentMediaItem ?: return
            if (old.mediaId != t.id) return
            val meta = old.mediaMetadata.buildUpon().setArtist(line.ifEmpty { t.artist }).build()
            p.replaceMediaItem(at, old.buildUpon().setMediaMetadata(meta).setRequestMetadata(address(t)).build())
        }
    }

    private fun address(t: Track) = MediaItem.RequestMetadata.Builder().setMediaUri(Uri.parse(t.uri)).build()

    private fun item(t: Track): MediaItem {
        known[t.id] = t
        val meta = MediaMetadata.Builder().setTitle(t.title).setArtist(t.artist).setAlbumTitle(t.album)
        if (t.remote) {
            // the system cannot send the password itself, so it goes in the address the server also accepts
            val id = t.id.removePrefix("server:")
            meta.setArtworkUri(Uri.parse("${Library.base}/api/cover/$id").buildUpon().appendQueryParameter("key", Library.password).build())
        }
        return MediaItem.Builder().setMediaId(t.id).setUri(t.uri).setRequestMetadata(address(t)).setMediaMetadata(meta.build()).build()
    }

    fun play(t: Track, list: List<Track>) {
        val p = controller ?: return
        source = list
        var order = list
        var start = list.indexOfFirst { it.id == t.id }.coerceAtLeast(0)
        if (shuffle) {
            order = listOf(t) + list.filter { it.id != t.id }.shuffled()
            start = 0
        }
        p.setMediaItems(order.map { item(it) }, start, 0L)
        p.prepare()
        p.play()
    }

    fun shufflePlay(list: List<Track>) {
        if (list.isEmpty()) return
        shuffle = true
        play(list.random(), list)
    }

    fun toggle() {
        val p = controller ?: return
        if (p.isPlaying) p.pause() else p.play()
    }

    fun next() {
        controller?.seekToNextMediaItem()
    }

    fun previous() {
        controller?.seekToPrevious()
    }

    fun seek(to: Long) {
        controller?.seekTo(to)
        position = to
    }

    fun toggleShuffle() {
        shuffle = !shuffle
        val p = controller ?: return
        val now = current ?: return
        val from = p.currentMediaItemIndex + 1
        val rest = if (shuffle) {
            queue.shuffled()
        } else {
            val at = source.indexOfFirst { it.id == now.id }
            if (at < 0) return
            source.drop(at + 1)
        }
        p.removeMediaItems(from, p.mediaItemCount)
        p.addMediaItems(rest.map { item(it) })
    }

    fun cycleRepeat() {
        val p = controller ?: return
        p.repeatMode = when (p.repeatMode) {
            Player.REPEAT_MODE_OFF -> Player.REPEAT_MODE_ALL
            Player.REPEAT_MODE_ALL -> Player.REPEAT_MODE_ONE
            else -> Player.REPEAT_MODE_OFF
        }
    }

    fun playNext(t: Track) {
        val p = controller ?: return
        if (current == null) play(t, listOf(t)) else p.addMediaItem(p.currentMediaItemIndex + 1, item(t))
    }

    fun addToQueue(t: Track) {
        val p = controller ?: return
        if (current == null) play(t, listOf(t)) else p.addMediaItem(item(t))
    }

    fun jump(index: Int) {
        val p = controller ?: return
        p.seekTo(p.currentMediaItemIndex + 1 + index, 0L)
        p.play()
    }

    fun remove(index: Int) {
        val p = controller ?: return
        p.removeMediaItem(p.currentMediaItemIndex + 1 + index)
    }
}
