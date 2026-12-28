package app.sloppify.android

import android.Manifest
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.*
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

fun rgb(v: Int) = Color(0xFF000000 or v.toLong())

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        Library.init(this)
        Playing.connect(this)
        setContent { Sloppify() }
    }
}

@Composable
fun SloppifyTheme(content: @Composable () -> Unit) {
    val c = Library.colors
    val scheme = darkColorScheme(
        primary = rgb(c.accent), onPrimary = rgb(c.background), background = rgb(c.background), onBackground = rgb(c.text),
        surface = rgb(c.background), onSurface = rgb(c.text), onSurfaceVariant = rgb(c.muted), surfaceVariant = rgb(c.surface),
        surfaceContainer = rgb(c.surface), surfaceContainerLow = rgb(c.surface), surfaceContainerHigh = rgb(c.surface),
        secondaryContainer = rgb(c.accent).copy(alpha = 0.25f), onSecondaryContainer = rgb(c.text),
    )
    val font = FontFamily(Font(R.font.montserrat))
    val t = Typography()
    MaterialTheme(
        colorScheme = scheme,
        typography = Typography(
            headlineSmall = t.headlineSmall.copy(fontFamily = font), titleLarge = t.titleLarge.copy(fontFamily = font),
            titleMedium = t.titleMedium.copy(fontFamily = font), bodyLarge = t.bodyLarge.copy(fontFamily = font),
            bodyMedium = t.bodyMedium.copy(fontFamily = font), bodySmall = t.bodySmall.copy(fontFamily = font),
            labelLarge = t.labelLarge.copy(fontFamily = font), labelMedium = t.labelMedium.copy(fontFamily = font),
        ),
        content = content,
    )
}

private val tabs: List<Pair<String, ImageVector>> = listOf(
    "library" to Icons.Filled.LibraryMusic,
    "search" to Icons.Filled.Search,
    "playlists" to Icons.Filled.QueueMusic,
    "settings" to Icons.Filled.Settings,
)

@Composable
fun Sloppify() {
    var tab by rememberSaveable { mutableStateOf(0) }
    // what was open in a tab, and how far down, is still there when coming back to it
    val kept = rememberSaveableStateHolder()
    var full by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val permission = if (Build.VERSION.SDK_INT >= 33) Manifest.permission.READ_MEDIA_AUDIO else Manifest.permission.READ_EXTERNAL_STORAGE
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { scope.launch { Library.scan() } }
    LaunchedEffect(Unit) {
        val wanted = if (Build.VERSION.SDK_INT >= 33) arrayOf(permission, Manifest.permission.POST_NOTIFICATIONS) else arrayOf(permission)
        ask.launch(wanted)
        Library.connect()
    }
    val all = Library.scanned && Library.asked
    LaunchedEffect(Playing.ready, Library.scanned, all) { if (Playing.ready && Library.scanned) Playing.restore(all) }
    SloppifyTheme {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            Box(Modifier.fillMaxSize()) {
                Column(Modifier.fillMaxSize().statusBarsPadding()) {
                    Box(Modifier.weight(1f)) {
                        kept.SaveableStateProvider(tab) {
                            when (tab) {
                                0 -> LibraryScreen()
                                1 -> SearchScreen()
                                2 -> PlaylistsScreen()
                                else -> SettingsScreen()
                            }
                        }
                    }
                    Mini { full = true }
                    NavigationBar(containerColor = MaterialTheme.colorScheme.surfaceVariant) {
                        tabs.forEachIndexed { i, (name, icon) ->
                            NavigationBarItem(selected = tab == i, onClick = { tab = i }, icon = { Icon(icon, name) }, label = { Text(name) })
                        }
                    }
                }
                AnimatedVisibility(full && Playing.current != null, enter = slideInVertically { it }, exit = slideOutVertically { it }) {
                    BackHandler { full = false }
                    NowPlaying { full = false }
                }
            }
        }
    }
}

@Composable
private fun Mini(open: () -> Unit) {
    val t = Playing.current ?: return
    Row(
        Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceVariant).clickable(onClick = open).padding(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(t, Modifier.size(44.dp))
        Column(Modifier.weight(1f).padding(horizontal = 10.dp)) {
            Text(t.title, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(t.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        IconButton(onClick = { Playing.toggle() }) { Icon(if (Playing.playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, "play or pause") }
        IconButton(onClick = { Playing.next() }) { Icon(Icons.Filled.SkipNext, "next") }
    }
}
