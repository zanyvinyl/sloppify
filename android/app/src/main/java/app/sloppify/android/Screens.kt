@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class, androidx.compose.foundation.ExperimentalFoundationApi::class)

package app.sloppify.android

import android.graphics.ImageDecoder
import android.graphics.drawable.AnimatedImageDrawable
import android.widget.ImageView
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.launch
import java.io.File

val corner get() = RoundedCornerShape(Library.colors.rounding.dp)

@Composable
fun Cover(t: Track, modifier: Modifier) {
    var bitmap by remember(t.id) { mutableStateOf<android.graphics.Bitmap?>(null) }
    LaunchedEffect(t.id) { bitmap = Library.cover(t) }
    Box(modifier.clip(corner).background(MaterialTheme.colorScheme.surfaceVariant), contentAlignment = Alignment.Center) {
        val b = bitmap
        if (b != null) {
            Image(b.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        } else {
            Icon(Icons.Filled.MusicNote, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/** the playlist's picture (a gif keeps moving), or its first letter */
@Composable
fun PlaylistTile(p: Playlist, modifier: Modifier) {
    val context = LocalContext.current
    Box(modifier.clip(corner).background(MaterialTheme.colorScheme.surfaceVariant), contentAlignment = Alignment.Center) {
        val file = p.image
        if (file == null) {
            Text(p.name.take(1).uppercase(), style = MaterialTheme.typography.titleLarge)
        } else {
            key(file) {
                AndroidView(
                    factory = {
                        ImageView(it).apply {
                            scaleType = ImageView.ScaleType.CENTER_CROP
                            runCatching {
                                val source = ImageDecoder.createSource(File(context.filesDir, file))
                                val d = ImageDecoder.decodeDrawable(source) { decoder, info, _ ->
                                    val side = maxOf(info.size.width, info.size.height)
                                    if (side > 640) decoder.setTargetSampleSize(side / 640 + 1)
                                }
                                setImageDrawable(d)
                                (d as? AnimatedImageDrawable)?.start()
                            }
                        }
                    },
                    modifier = Modifier.fillMaxSize(),
                )
            }
        }
    }
}

@Composable
fun SongRow(t: Track, list: List<Track>, playlist: String? = null) {
    var menu by remember { mutableStateOf(false) }
    val haptic = LocalHapticFeedback.current
    Row(
        Modifier.fillMaxWidth()
            .combinedClickable(
                onClick = { Playing.play(t, list) },
                onLongClick = {
                    haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                    menu = true
                },
            )
            .padding(horizontal = 14.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(t, Modifier.size(46.dp))
        Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
            val now = Playing.current?.id == t.id
            Text(t.title, maxLines = 1, overflow = TextOverflow.Ellipsis, color = if (now) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface)
            Text(t.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        IconButton(onClick = { menu = true }) { Icon(Icons.Filled.MoreVert, "more") }
    }
    if (menu) SongMenu(t, playlist) { menu = false }
}

@Composable
fun MenuItem(label: String, onClick: () -> Unit) {
    Text(label, Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 24.dp, vertical = 14.dp))
}

@Composable
private fun SongMenu(t: Track, playlist: String?, close: () -> Unit) {
    var adding by remember { mutableStateOf(false) }
    ModalBottomSheet(onDismissRequest = close) {
        LazyColumn(Modifier.navigationBarsPadding()) {
            item { Text(t.title, Modifier.padding(horizontal = 24.dp, vertical = 8.dp), style = MaterialTheme.typography.titleMedium) }
            if (adding) {
                items(Library.playlists, key = { it.id }) { p -> MenuItem(p.name) { Library.addTo(p.id, t.id); close() } }
                item { MenuItem("new playlist") { Library.newPlaylist("playlist ${Library.playlists.size + 1}", listOf(t.id)); close() } }
            } else {
                item { MenuItem("play next") { Playing.playNext(t); close() } }
                item { MenuItem("add to queue") { Playing.addToQueue(t); close() } }
                item { MenuItem("add to playlist") { adding = true } }
                if (playlist != null) item { MenuItem("remove from this playlist") { Library.removeFrom(playlist, t.id); close() } }
                item { MenuItem(if (t.id in Library.liked) "unlike" else "like") { Library.toggleLike(t.id); close() } }
            }
        }
    }
}

/** round play and soft shuffle, like the desktop app */
@Composable
fun PlayButtons(list: List<Track>) {
    Row(Modifier.padding(horizontal = 14.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        FilledIconButton(onClick = { list.firstOrNull()?.let { Playing.play(it, list) } }, Modifier.size(52.dp), shape = CircleShape) {
            Icon(Icons.Filled.PlayArrow, "play")
        }
        FilledTonalIconButton(onClick = { Playing.shufflePlay(list) }, Modifier.size(52.dp), shape = CircleShape) {
            Icon(Icons.Filled.Shuffle, "shuffle", tint = MaterialTheme.colorScheme.primary)
        }
    }
}

@Composable
fun SongList(list: List<Track>, playlist: String? = null, header: @Composable () -> Unit = {}) {
    LazyColumn(Modifier.fillMaxSize()) {
        item { header() }
        item { PlayButtons(list) }
        items(list) { SongRow(it, list, playlist) }
    }
}

@Composable
private fun Heading(title: String, back: (() -> Unit)? = null) {
    Row(Modifier.padding(horizontal = 14.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
        if (back != null) IconButton(onClick = back) { Icon(Icons.Filled.ArrowBack, "back") }
        Text(title, style = MaterialTheme.typography.headlineSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
fun LibraryScreen() {
    var view by remember { mutableStateOf(0) }
    var open by remember { mutableStateOf<String?>(null) }
    val all = Library.all
    val name = open
    if (name != null) {
        BackHandler { open = null }
        val songs = if (view == 1) all.filter { it.album == name }.sortedBy { it.trackNo } else all.filter { it.artist == name }
        SongList(songs) { Heading(name) { open = null } }
        return
    }
    Column {
        Heading("library")
        Row(Modifier.padding(horizontal = 14.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            listOf("songs", "albums", "artists").forEachIndexed { i, label ->
                FilterChip(selected = view == i, onClick = { view = i }, label = { Text(label) })
            }
        }
        if (view == 0) {
            if (all.isEmpty()) {
                Text("no music yet: allow access to your audio files, or connect to your song server in settings", Modifier.padding(20.dp))
            } else {
                SongList(all)
            }
        } else {
            val names = all.map { if (view == 1) it.album else it.artist }.filter { it.isNotEmpty() }.distinct().sortedBy { it.lowercase() }
            LazyColumn(Modifier.fillMaxSize()) {
                items(names, key = { it }) { n -> MenuItem(n) { open = n } }
            }
        }
    }
}

@Composable
fun SearchScreen() {
    var query by remember { mutableStateOf("") }
    Column {
        OutlinedTextField(query, { query = it }, Modifier.fillMaxWidth().padding(14.dp), placeholder = { Text("search all songs") }, singleLine = true)
        val words = query.lowercase().split(' ').filter { it.isNotEmpty() }
        val hits = if (words.isEmpty()) emptyList() else Library.all.filter { t ->
            val hay = "${t.title} ${t.artist} ${t.album}".lowercase()
            words.all { it in hay }
        }
        LazyColumn(Modifier.fillMaxSize()) { items(hits) { SongRow(it, hits) } }
    }
}

@Composable
private fun NameDialog(start: String, done: (String) -> Unit, close: () -> Unit) {
    var name by remember { mutableStateOf(start) }
    AlertDialog(
        onDismissRequest = close,
        title = { Text("playlist name") },
        text = { OutlinedTextField(name, { name = it }, singleLine = true) },
        confirmButton = { TextButton(onClick = { done(name); close() }) { Text("save") } },
        dismissButton = { TextButton(onClick = close) { Text("cancel") } },
    )
}

@Composable
fun PlaylistsScreen() {
    var open by remember { mutableStateOf<String?>(null) }
    var naming by remember { mutableStateOf(false) }
    val id = open
    if (id == "liked") {
        BackHandler { open = null }
        SongList(Library.liked.mapNotNull { Library.track(it) }) { Heading("liked") { open = null } }
        return
    }
    val p = Library.playlists.firstOrNull { it.id == id }
    if (p != null) {
        BackHandler { open = null }
        PlaylistScreen(p) { open = null }
        return
    }
    LazyColumn(Modifier.fillMaxSize()) {
        item {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) { Heading("playlists") }
                IconButton(onClick = { naming = true }) { Icon(Icons.Filled.Add, "new playlist") }
            }
        }
        item { MenuItem("liked (${Library.liked.size})") { open = "liked" } }
        items(Library.playlists, key = { it.id }) { list ->
            Row(Modifier.fillMaxWidth().clickable { open = list.id }.padding(horizontal = 14.dp, vertical = 7.dp), verticalAlignment = Alignment.CenterVertically) {
                PlaylistTile(list, Modifier.size(52.dp))
                Column(Modifier.padding(start = 12.dp)) {
                    Text(list.name)
                    Text("${list.tracks.size} songs", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
    if (naming) NameDialog("", { Library.newPlaylist(it) }) { naming = false }
}

@Composable
private fun PlaylistScreen(p: Playlist, back: () -> Unit) {
    var renaming by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri -> if (uri != null) Library.setImage(p.id, uri) }
    fun choose() = pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
    val songs = p.tracks.mapNotNull { Library.track(it) }
    SongList(songs, p.id) {
        Column {
            Heading(p.name, back)
            Row(Modifier.padding(horizontal = 14.dp), verticalAlignment = Alignment.CenterVertically) {
                PlaylistTile(p, Modifier.size(112.dp).clickable { choose() })
                Column(Modifier.padding(start = 12.dp)) {
                    Text("playlist · ${songs.size} songs", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    TextButton(onClick = { choose() }) { Text("set image...") }
                    if (p.image != null) TextButton(onClick = { Library.setImage(p.id, null) }) { Text("remove image") }
                    Row {
                        IconButton(onClick = { renaming = true }) { Icon(Icons.Filled.Edit, "rename") }
                        IconButton(onClick = { deleting = true }) { Icon(Icons.Filled.Delete, "delete playlist") }
                    }
                }
            }
        }
    }
    if (renaming) NameDialog(p.name, { Library.rename(p.id, it) }) { renaming = false }
    if (deleting) {
        AlertDialog(
            onDismissRequest = { deleting = false },
            title = { Text("delete ${p.name}?") },
            confirmButton = { TextButton(onClick = { deleting = false; Library.delete(p.id); back() }) { Text("delete") } },
            dismissButton = { TextButton(onClick = { deleting = false }) { Text("cancel") } },
        )
    }
}

@Composable
fun SettingsScreen() {
    val scope = rememberCoroutineScope()
    var note by remember { mutableStateOf("") }
    val theme = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri -> if (uri != null) note = Library.importTheme(uri) }
    LazyColumn(Modifier.fillMaxSize().padding(horizontal = 14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        item { Heading("settings") }
        item { Text("song server", style = MaterialTheme.typography.titleMedium) }
        item { OutlinedTextField(Library.server, { Library.server = it }, Modifier.fillMaxWidth(), placeholder = { Text("address, like 192.168.1.20:7878") }, singleLine = true) }
        item { OutlinedTextField(Library.password, { Library.password = it }, Modifier.fillMaxWidth(), placeholder = { Text("password") }, singleLine = true, visualTransformation = PasswordVisualTransformation()) }
        item {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { Library.saveSettings(); scope.launch { Library.connect() } }) { Text("connect") }
                if (Library.remote.isNotEmpty()) TextButton(onClick = { Library.disconnect() }) { Text("disconnect") }
            }
        }
        item { Text(Library.status, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        item {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("lyrics in the lock screen player", Modifier.weight(1f))
                Switch(Library.lockLyrics, { Library.lockLyrics = it; Library.saveSettings() })
            }
        }
        item { Button(onClick = { scope.launch { Library.scan() } }) { Text("look for new music on this phone") } }
        item { Text("theme", style = MaterialTheme.typography.titleMedium) }
        item {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { theme.launch(arrayOf("*/*")) }) { Text("import .zcfg") }
                TextButton(onClick = { Library.resetTheme() }) { Text("default") }
            }
        }
        item { Text(note) }
    }
}
