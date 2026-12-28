@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package app.sloppify.android

import android.app.PendingIntent
import android.content.Intent
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture

/** Keeps the music going in the background and feeds the system's player (lock screen, headphones). */
class PlaybackService : MediaSessionService() {
    private var session: MediaSession? = null

    companion object {
        private var running: ExoPlayer? = null

        /** for the sleep timer: the player itself stops exactly between two songs */
        fun stopAfterSong(on: Boolean) {
            running?.pauseAtEndOfMediaItems = on
        }
    }

    override fun onCreate() {
        super.onCreate()
        Library.init(this)
        // the server password goes with requests to the server, and nowhere else
        val data = ResolvingDataSource.Factory(DefaultDataSource.Factory(this)) { spec ->
            val at = Library.base
            if (at.isNotEmpty() && Library.password.isNotEmpty() && spec.uri.toString().startsWith("$at/")) {
                spec.withAdditionalHeaders(mapOf("Authorization" to "Bearer ${Library.password}"))
            } else {
                spec
            }
        }
        val player = ExoPlayer.Builder(this)
            .setMediaSourceFactory(DefaultMediaSourceFactory(data))
            .setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(), true)
            .setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_NETWORK)
            .build()
        running = player
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        session = MediaSession.Builder(this, player)
            .setSessionActivity(open)
            .setCallback(object : MediaSession.Callback {
                // addresses are dropped on the way here, so they travel beside the item
                override fun onAddMediaItems(
                    mediaSession: MediaSession,
                    controller: MediaSession.ControllerInfo,
                    mediaItems: MutableList<MediaItem>,
                ): ListenableFuture<MutableList<MediaItem>> = Futures.immediateFuture(
                    mediaItems.map { it.buildUpon().setUri(it.requestMetadata.mediaUri).build() }.toMutableList(),
                )
            })
            .build()
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo) = session

    override fun onDestroy() {
        running = null
        session?.run {
            player.release()
            release()
        }
        session = null
        super.onDestroy()
    }
}
