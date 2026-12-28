@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package app.sloppify.android

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.media3.common.Player

private fun clock(ms: Long) = "%d:%02d".format(ms / 60000, ms / 1000 % 60)

@Composable
fun NowPlaying(close: () -> Unit) {
    val t = Playing.current ?: return
    var showLyrics by remember { mutableStateOf(false) }
    var showQueue by remember { mutableStateOf(false) }
    var dragging by remember { mutableStateOf<Float?>(null) }
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        Column(Modifier.fillMaxSize().systemBarsPadding().padding(horizontal = 22.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = close) { Icon(Icons.Filled.KeyboardArrowDown, "close") }
                Spacer(Modifier.weight(1f))
                SleepButton()
            }
            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                if (showLyrics) LyricsView() else Cover(t, Modifier.fillMaxWidth().aspectRatio(1f, matchHeightConstraintsFirst = false), side = 640)
            }
            Row(Modifier.fillMaxWidth().padding(top = 14.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(t.title, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(t.artist, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                IconButton(onClick = { Library.toggleLike(t.id) }) {
                    Icon(if (t.id in Library.liked) Icons.Filled.Favorite else Icons.Filled.FavoriteBorder, "like")
                }
            }
            val length = Playing.duration.coerceAtLeast(1)
            Slider(
                value = dragging ?: (Playing.position.toFloat() / length).coerceIn(0f, 1f),
                onValueChange = { dragging = it },
                onValueChangeFinished = {
                    dragging?.let { Playing.seek((it * length).toLong()) }
                    dragging = null
                },
            )
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text(clock(Playing.position), style = MaterialTheme.typography.bodySmall)
                Text(clock(Playing.duration), style = MaterialTheme.typography.bodySmall)
            }
            val on = MaterialTheme.colorScheme.primary
            val off = MaterialTheme.colorScheme.onSurfaceVariant
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = { Playing.toggleShuffle() }) { Icon(Icons.Filled.Shuffle, "shuffle", tint = if (Playing.shuffle) on else off) }
                IconButton(onClick = { Playing.previous() }) { Icon(Icons.Filled.SkipPrevious, "previous", Modifier.size(36.dp)) }
                FilledIconButton(onClick = { Playing.toggle() }, Modifier.size(68.dp)) {
                    Icon(if (Playing.playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, "play or pause", Modifier.size(36.dp))
                }
                IconButton(onClick = { Playing.next() }) { Icon(Icons.Filled.SkipNext, "next", Modifier.size(36.dp)) }
                IconButton(onClick = { Playing.cycleRepeat() }) {
                    Icon(
                        if (Playing.repeatMode == Player.REPEAT_MODE_ONE) Icons.Filled.RepeatOne else Icons.Filled.Repeat,
                        "repeat", tint = if (Playing.repeatMode == Player.REPEAT_MODE_OFF) off else on,
                    )
                }
            }
            Row(Modifier.fillMaxWidth().padding(bottom = 8.dp), horizontalArrangement = Arrangement.SpaceBetween) {
                IconButton(onClick = { showLyrics = !showLyrics }) { Icon(Icons.Filled.Lyrics, "lyrics", tint = if (showLyrics) on else off) }
                IconButton(onClick = { showQueue = true }) { Icon(Icons.Filled.QueueMusic, "queue", tint = off) }
            }
        }
    }
    if (showQueue) {
        ModalBottomSheet(onDismissRequest = { showQueue = false }) {
            LazyColumn(Modifier.navigationBarsPadding()) {
                item { Text("next in queue", Modifier.padding(horizontal = 24.dp, vertical = 8.dp), style = MaterialTheme.typography.titleMedium) }
                itemsIndexed(Playing.queue) { i, q ->
                    Row(Modifier.fillMaxWidth().clickable { Playing.jump(i) }.padding(horizontal = 18.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                        Cover(q, Modifier.size(40.dp))
                        Text(q.title, Modifier.weight(1f).padding(horizontal = 12.dp), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        IconButton(onClick = { Playing.remove(i) }) { Icon(Icons.Filled.Close, "remove") }
                    }
                }
            }
        }
    }
}

@Composable
private fun SleepButton() {
    var open by remember { mutableStateOf(false) }
    val on = Playing.sleepAt > 0 || Playing.sleepAfterSong
    // (reading the position keeps the time that is left up to date)
    val left = if (Playing.sleepAt > 0 && Playing.position >= 0) (Playing.sleepAt - System.currentTimeMillis()).coerceAtLeast(0) else 0
    if (Playing.sleepAt > 0) Text(clock(left), style = MaterialTheme.typography.bodySmall)
    if (Playing.sleepAfterSong) Text("after this song", style = MaterialTheme.typography.bodySmall)
    Box {
        IconButton(onClick = { open = true }) {
            Icon(Icons.Filled.Bedtime, "sleep timer", tint = if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            fun pick(minutes: Int) {
                Playing.sleep(minutes)
                open = false
            }
            for (m in listOf(15, 30, 45, 60, 90)) DropdownMenuItem(text = { Text("stop in $m minutes") }, onClick = { pick(m) })
            DropdownMenuItem(text = { Text("stop after this song") }, onClick = { pick(0) })
            if (on) DropdownMenuItem(text = { Text("turn off") }, onClick = { Playing.cancelSleep(); open = false })
        }
    }
}

@Composable
private fun LyricsView() {
    val l = Playing.lyrics
    if (l == null || l.lines.isEmpty()) {
        Text("no lyrics found", color = MaterialTheme.colorScheme.onSurfaceVariant)
        return
    }
    val now = l.index(Playing.position)
    val state = rememberLazyListState()
    LaunchedEffect(now) { if (now >= 0) state.animateScrollToItem((now - 2).coerceAtLeast(0)) }
    LazyColumn(Modifier.fillMaxSize(), state = state) {
        itemsIndexed(l.lines) { i, line ->
            Text(
                line.text.ifEmpty { "♪" },
                Modifier.fillMaxWidth().clickable(enabled = l.synced) { Playing.seek(line.at) }.padding(vertical = 8.dp),
                style = MaterialTheme.typography.titleLarge,
                textAlign = TextAlign.Center,
                color = if (!l.synced || i == now) MaterialTheme.colorScheme.onBackground else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
