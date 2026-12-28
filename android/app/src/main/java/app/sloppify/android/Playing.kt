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

    /** writes happen one after the other, off the main thread */
    private val disk = Dispatchers.IO.limitedParallelism(1)
    private var saved: Pair<List<String>, List<String>>? = null
    private var savedAt = 0L
    private var restored = false
    private var sleepJob: Job? = null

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

    /** the system's side of the player is there */
    var ready by mutableStateOf(false)
        private set

    /** when the music stops by itself, in milliseconds since 1970; 0 when it does not */
    var sleepAt by mutableStateOf(0L)
        private set
    var sleepAfterSong by mutableStateOf(false)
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

                    override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
                        if (reason == Player.PLAY_WHEN_READY_CHANGE_REASON_END_OF_MEDIA_ITEM) cancelSleep()
                    }
                })
                refresh()
                ready = true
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
        position = p.currentPosition
        val now = p.currentMediaItem?.let { known[it.mediaId] }
        // (not known by the player before it has opened the song)
        duration = if (p.duration > 0) p.duration else now?.duration ?: 0
        if (now?.id != current?.id) {
            current = now
            lyrics = null
            shownLine = ""
            lyricsJob?.cancel()
            val c = context
            if (now != null && c != null) lyricsJob = scope.launch { lyrics = Lyrics.find(c, now) }
        }
        queue = (p.currentMediaItemIndex + 1 until p.mediaItemCount).mapNotNull { known[p.getMediaItemAt(it).mediaId] }
        save(p)
    }

    private fun save(p: Player) {
        if (p.mediaItemCount == 0) return
        savedAt = System.currentTimeMillis()
        Library.savePlace(p.currentMediaItemIndex, p.currentPosition, shuffle, p.repeatMode)
        val now = (0 until p.mediaItemCount).map { p.getMediaItemAt(it).mediaId } to source.map { it.id }
        if (now != saved) {
            saved = now
            scope.launch(disk) { runCatching { Library.saveQueue(now.first, now.second) } }
        }
    }

    /**
     * Puts the last queue back, without starting it. Songs of the server are only known once it has answered, so this
     * waits for them unless `last` says that no more are coming.
     */
    fun restore(last: Boolean) {
        val p = controller ?: return
        if (restored) return
        if (p.mediaItemCount > 0) {
            restored = true
            return
        }
        val s = Library.session()
        if (s == null || s.queue.isEmpty()) {
            restored = true
            return
        }
        val songs = s.queue.map { Library.track(it) }
        if (!last && songs.any { it == null }) return
        restored = true
        val here = songs.filterNotNull()
        if (here.isEmpty()) return
        val playing = songs.getOrNull(s.at)
        shuffle = s.shuffle
        source = s.source.mapNotNull { Library.track(it) }
        p.repeatMode = s.repeat
        val at = songs.take(s.at).count { it != null }.coerceAtMost(here.size - 1)
        p.setMediaItems(here.map { item(it) }, at, if (playing == null) 0L else s.position)
    }

    /** stops the music in so many minutes, or at the end of this song when that is 0 */
    fun sleep(minutes: Int) {
        cancelSleep()
        if (minutes == 0) {
            sleepAfterSong = true
            PlaybackService.stopAfterSong(true)
            return
        }
        sleepAt = System.currentTimeMillis() + minutes * 60_000L
        sleepJob = scope.launch {
            // (looked at again and again, because a plain delay stands still while the phone sleeps)
            while (System.currentTimeMillis() < sleepAt) delay(1000)
            controller?.pause()
            sleepAt = 0
        }
    }

    fun cancelSleep() {
        sleepJob?.cancel()
        sleepAt = 0
        sleepAfterSong = false
        PlaybackService.stopAfterSong(false)
    }

    /** also after an error, or when the queue was only put back: the player has to open the song first then */
    private fun start(p: Player) {
        if (p.playbackState == Player.STATE_ENDED) p.seekTo(0, 0L)
        if (p.playbackState == Player.STATE_IDLE) p.prepare()
        p.play()
    }

    private fun tick() {
        val p = controller ?: return
        position = p.currentPosition
        if (p.isPlaying && System.currentTimeMillis() - savedAt > 5000) save(p)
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
        restored = true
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
        if (p.isPlaying) p.pause() else start(p)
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
        start(p)
    }

    fun remove(index: Int) {
        val p = controller ?: return
        p.removeMediaItem(p.currentMediaItemIndex + 1 + index)
    }
}
