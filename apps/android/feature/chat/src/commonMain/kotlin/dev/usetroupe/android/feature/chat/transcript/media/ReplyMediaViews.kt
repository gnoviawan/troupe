package dev.usetroupe.android.feature.chat.transcript.media

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.parseDataUrl
import dev.usetroupe.android.feature.chat.ioDispatcher
import dev.usetroupe.android.feature.chat.transcript.LocalTranscriptPlace
import dev.usetroupe.android.feature.chat.transcript.markdown.MediaAltChip
import dev.usetroupe.android.feature.chat.transcript.markdown.cardSurface
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okio.FileSystem
import okio.IOException
import okio.SYSTEM

private val MediaShape = RoundedCornerShape(16.dp)
private val GridHeight = 204.dp
private val GridGap = 4.dp

/** The place held for a lone picture whose shape is not known yet. */
private val UnknownHeight = 160.dp

/**
 * A reply's media run (v2 E3): consecutive images as the grid, each video as a 190dp tile, each
 * audio clip as a waveform row, unloadable urls as the alt chip. [onOpen] gets the index into
 * [lightboxItems] of [items].
 */
@Composable
fun ReplyMediaBlock(items: List<ReplyMediaItem>, onOpen: (index: Int) -> Unit, modifier: Modifier = Modifier) {
    val segments = remember(items) { mediaSegments(items) }
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        segments.forEach { segment ->
            when (segment) {
                is MediaSegment.Images -> ImageGridView(segment.items) { onOpen(segment.firstOpenIndex + it) }
                is MediaSegment.Video -> VideoTile(segment.item) { onOpen(segment.openIndex) }
                is MediaSegment.Audio -> AudioRow(segment.item)
                is MediaSegment.Unloadable -> MediaAltChip(segment.item.alt)
            }
        }
    }
}

@Composable
private fun ImageGridView(images: List<ReplyMediaItem>, onOpen: (Int) -> Unit) {
    when (val grid = imageGrid(images.size)) {
        null -> Unit
        ImageGrid.Single -> LoneImage(images[0]) { onOpen(0) }
        ImageGrid.SideBySide -> Row(
            Modifier.fillMaxWidth().height(GridHeight).clip(MediaShape),
            horizontalArrangement = Arrangement.spacedBy(GridGap),
        ) {
            images.forEachIndexed { i, item ->
                ImageTile(item, rememberMediaImage(item.url, TILE_IMAGE_PX), Modifier.weight(1f).fillMaxHeight()) { onOpen(i) }
            }
        }
        is ImageGrid.Mosaic -> Row(
            Modifier.fillMaxWidth().height(GridHeight).clip(MediaShape),
            horizontalArrangement = Arrangement.spacedBy(GridGap),
        ) {
            ImageTile(images[0], rememberMediaImage(images[0].url, TILE_IMAGE_PX), Modifier.weight(2f).fillMaxHeight()) { onOpen(0) }
            Column(Modifier.weight(1f).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(GridGap)) {
                ImageTile(images[1], rememberMediaImage(images[1].url, TILE_IMAGE_PX), Modifier.weight(1f).fillMaxWidth(), small = true) { onOpen(1) }
                ImageTile(images[2], rememberMediaImage(images[2].url, TILE_IMAGE_PX), Modifier.weight(1f).fillMaxWidth(), more = grid.hidden, small = true) { onOpen(2) }
            }
        }
    }
}

/** A picture on its own, at its own shape as soon as that is known: from an earlier time, or from its first bytes. */
@Composable
private fun LoneImage(item: ReplyMediaItem, onOpen: () -> Unit) {
    val state = rememberMediaImage(item.url, TILE_IMAGE_PX)
    val failed = state is MediaImageState.Failed && !state.isAway
    val aspect = when (state) {
        is MediaImageState.Failed -> if (failed) null else LocalMediaLoader.current.ratio(item.url)?.let(::keptAspect)
        is MediaImageState.Ready -> singleImageAspect(state.bitmap.width, state.bitmap.height)
        is MediaImageState.Loading -> state.ratio?.let(::keptAspect)
    }
    val room = remember { PictureRoom() }
    val density = LocalDensity.current
    room.take(aspect, reason = failed, unknown = with(density) { UnknownHeight.roundToPx() }, LocalTranscriptPlace.current)
    Box(Modifier.fillMaxWidth().then(room.placed).heightIn(min = with(density) { room.least.toDp() })) {
        if (state is MediaImageState.Failed && failed) {
            MediaFailedChip(item.name, state.why)
        } else {
            val size = if (aspect == null) Modifier.height(UnknownHeight) else Modifier.aspectRatio(aspect)
            ImageTile(item, state, Modifier.fillMaxWidth().then(size).clip(MediaShape), onClick = onOpen)
        }
    }
}

private const val CHIP_NAME = 48
private const val TIGHT_CHIP_NAME = 16

/** The reason ends the sentence, so a long [name] is cut to [room] letters and the lines are not. */
private fun shortReason(name: String, why: MediaFailure, plays: Boolean, room: Int): String =
    mediaFailureText(if (name.length <= room) name else name.take(room - 1).trimEnd() + "…", why, plays)

/** Why [name] is not shown, where no tile stands for it. */
@Composable
internal fun MediaFailedChip(name: String, why: MediaFailure, modifier: Modifier = Modifier, plays: Boolean = false) {
    MediaAltChip(shortReason(name, why, plays, CHIP_NAME), modifier, description = mediaFailureText(name, why, plays), maxLines = Int.MAX_VALUE)
}

/** Why [name] is not shown, inside its tile: that is the frame, and it says the reason to TalkBack. */
@Composable
internal fun MediaFailedWords(name: String, why: MediaFailure, modifier: Modifier = Modifier, plays: Boolean = false, small: Boolean = false) {
    val tight = small || largeLetters
    Text(
        shortReason(name, why, plays, if (tight) TIGHT_CHIP_NAME else CHIP_NAME),
        style = TroupeTheme.typography.caption,
        color = TroupeTheme.colors.mutedForeground,
        textAlign = TextAlign.Center,
        // In very large letters the last line would else be cut through its middle.
        overflow = TextOverflow.Ellipsis,
        modifier = modifier.clearAndSetSemantics {}.padding(8.dp).widthIn(max = 256.dp),
    )
}

private val largeLetters: Boolean
    @Composable get() = LocalDensity.current.fontScale > 1.3f

/** Stands for the words of [MediaFailure.Away] in a tile that has no room for them. A tap says them. */
@Composable
internal fun AwayGlyph() =
    Icon(TroupeIcons.WifiOff, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(20.dp))

/** A crop-filled tile on `muted`: a picture glyph until the pixels arrive, the reason when they never do. */
@Composable
private fun ImageTile(item: ReplyMediaItem, state: MediaImageState, modifier: Modifier, more: Int = 0, small: Boolean = false, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val label = (state as? MediaImageState.Failed)?.let { mediaFailureText(item.name, it.why) } ?: item.alt.ifEmpty { "image" }
    Box(
        modifier
            .background(colors.muted)
            .clickable(role = Role.Image, onClickLabel = "Open image", onClick = onClick)
            .semantics { contentDescription = if (more > 0) "$label, $more more" else label },
        contentAlignment = Alignment.Center,
    ) {
        when (state) {
            is MediaImageState.Ready -> Image(state.bitmap, contentDescription = null, modifier = Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            is MediaImageState.Loading -> Icon(TroupeIcons.ImageIcon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(20.dp))
            is MediaImageState.Failed -> if (small && state.isAway && largeLetters) AwayGlyph() else MediaFailedWords(item.name, state.why, small = small)
        }
        if (more > 0) {
            Box(Modifier.fillMaxSize().background(colors.background.copy(alpha = 0.6f)), contentAlignment = Alignment.Center) {
                Text("+$more", style = TroupeTheme.typography.body.copy(fontSize = 17.sp, lineHeight = 22.sp, fontWeight = FontWeight.Medium), color = colors.foreground)
            }
        }
    }
}

/**
 * v2 `.vid`: 190dp, the poster (or `muted`), a 52dp play disc, the duration badge once known. A video
 * on the computer is not fetched before it is played: its badge says how much that will load.
 */
@Composable
private fun VideoTile(item: ReplyMediaItem, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val info = rememberVideoInfo(item.url)
    val failure = info?.failure
    val away = failure == MediaFailure.Away
    if (failure != null && !away) return MediaFailedChip(item.name, failure, plays = true)
    val duration = info?.durationMs?.let(::formatDuration) ?: info?.sizeBytes?.let(::formatFileSize)
    val label = item.alt.ifEmpty { "video" }
    Box(
        Modifier
            .fillMaxWidth()
            .height(190.dp)
            .clip(MediaShape)
            .background(colors.muted)
            .clickable(role = Role.Button, onClickLabel = "Open video", onClick = onClick)
            .semantics { contentDescription = if (away) mediaFailureText(item.name, MediaFailure.Away, plays = true) else listOfNotNull("Video: $label", duration).joinToString(", ") },
    ) {
        info?.poster?.let { Image(it, contentDescription = null, modifier = Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
        if (away) {
            MediaFailedWords(item.name, MediaFailure.Away, Modifier.align(Alignment.Center), plays = true)
        } else {
            PlayDisc(Modifier.align(Alignment.Center))
        }
        if (duration != null) {
            Text(
                duration,
                style = TroupeTheme.typography.numeric.copy(fontSize = 13.sp, lineHeight = 18.sp),
                color = colors.foreground,
                modifier = Modifier
                    .align(Alignment.BottomEnd)
                    .padding(end = 10.dp, bottom = 9.dp)
                    .clip(RoundedCornerShape(7.dp))
                    .background(colors.background.copy(alpha = 0.7f))
                    .padding(horizontal = 7.dp, vertical = 1.dp),
            )
        }
    }
}

/** `.vid .pl`: `background` at 60% with a faint inner ring, the play glyph nudged right to sit optically centred. */
@Composable
internal fun PlayDisc(modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Box(
        modifier
            .size(52.dp)
            .clip(CircleShape)
            .background(colors.background.copy(alpha = 0.6f))
            .border(TroupeHairline.Thin, colors.foreground.copy(alpha = 0.15f), CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        PlayGlyph(18.dp, colors.foreground, Modifier.offset(x = 2.dp))
    }
}

/** Lucide `play` (filled): the icon set has no play glyph. */
@Composable
internal fun PlayGlyph(size: Dp, color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val path = Path().apply {
            moveTo(w * 0.25f, h * 0.125f)
            lineTo(w * 0.833f, h * 0.5f)
            lineTo(w * 0.25f, h * 0.875f)
            close()
        }
        drawPath(path, color)
        drawPath(path, color, style = Stroke(width = w / 12f, join = StrokeJoin.Round))
    }
}

private enum class AudioPhase { Idle, Preparing, Playing, Paused, Failed }

/**
 * One clip's [AudioPlayer]. https plays as the [loader] says; a `data:audio` payload is written
 * to the cache first because a player can't read a data URL. [release] frees the player and
 * the file; the row calls it when it leaves the screen.
 */
@Stable
private class AudioPlayback(private val url: String, private val loader: MediaLoader, private val scope: CoroutineScope) : AudioEvents {
    var phase by mutableStateOf(AudioPhase.Idle)
        private set
    var positionMs by mutableLongStateOf(0L)
        private set
    var durationMs by mutableStateOf<Long?>(null)
        private set

    private var player: AudioPlayer? = null
    private var released = false
    private val tempFile = FileSystem.SYSTEM_TEMPORARY_DIRECTORY / "reply-audio" / "${url.hashCode().toUInt()}.audio"

    fun toggle() {
        when (phase) {
            AudioPhase.Idle, AudioPhase.Failed -> prepare()
            AudioPhase.Preparing -> Unit
            AudioPhase.Playing -> {
                player?.pause()
                syncPosition()
                phase = AudioPhase.Paused
            }
            AudioPhase.Paused -> {
                player?.play()
                phase = AudioPhase.Playing
            }
        }
    }

    /** Null while there is nothing to go through, and on a phone that does not. */
    fun seek(): ((Long) -> Unit)? {
        if (phase != AudioPhase.Playing && phase != AudioPhase.Paused || (durationMs ?: 0) <= 0) return null
        return player?.seek?.let { go ->
            { ms ->
                go(ms)
                positionMs = ms
            }
        }
    }

    fun syncPosition() {
        player?.let { positionMs = it.positionMs }
    }

    fun release() {
        released = true
        releasePlayer()
        try {
            FileSystem.SYSTEM.delete(tempFile)
        } catch (_: IOException) {
            // The phone empties this folder by itself.
        }
    }

    private fun prepare() {
        releasePlayer()
        phase = AudioPhase.Preparing
        scope.launch {
            val source = source()
            if (released) {
                (source as? PlayState.InParts)?.parts?.close()
                return@launch
            }
            if (source == null) {
                phase = AudioPhase.Failed
                return@launch
            }
            player = audioPlayer(source, this@AudioPlayback)
        }
    }

    override fun onStart(durationMs: Long?) {
        this.durationMs = durationMs
        phase = AudioPhase.Playing
    }

    override fun onPause() {
        syncPosition()
        phase = AudioPhase.Paused
    }

    override fun onEnd() {
        positionMs = 0
        phase = AudioPhase.Paused
    }

    override fun onError() {
        releasePlayer()
        phase = AudioPhase.Failed
    }

    private suspend fun source(): PlayState.Playable? {
        val data = parseDataUrl(url)
        if (data == null) {
            val address = url.trim().takeIf { it.startsWith("https://", ignoreCase = true) } ?: return null
            return loader.play(address).first { it !is PlayState.Loading } as? PlayState.Playable
        }
        return withContext(ioDispatcher) {
            val bytes = data.bytes() ?: return@withContext null
            try {
                tempFile.parent?.let(FileSystem.SYSTEM::createDirectories)
                FileSystem.SYSTEM.write(tempFile) { write(bytes) }
                PlayState.Ready(tempFile.toString(), data.mime)
            } catch (_: IOException) {
                null
            }
        }
    }

    private fun releasePlayer() {
        player?.release()
        player = null
    }
}

/**
 * v2 `.aud`: a pill on the card surface; a 36dp keycap play button, the waveform (played bars
 * `foreground`, the rest muted at 50%), then the time. The whole row is the toggle, so the target
 * is the row's 52dp, not the 36dp disc.
 */
@Composable
internal fun AudioRow(item: ReplyMediaItem) {
    val colors = TroupeTheme.colors
    val scope = rememberCoroutineScope()
    val loader = LocalMediaLoader.current
    val playback = remember(item.url, loader) { AudioPlayback(item.url, loader, scope) }
    DisposableEffect(playback) { onDispose { playback.release() } }
    val info = rememberVideoInfo(item.url)
    val phase = playback.phase
    LaunchedEffect(playback, phase) {
        while (phase == AudioPhase.Playing) {
            playback.syncPosition()
            delay(100)
        }
    }
    val total = playback.durationMs ?: info?.durationMs
    var held by remember(playback) { mutableStateOf<Float?>(null) }
    // The position ticks every 100ms; only a change of the shown second recomposes the row.
    val time by remember(playback, total) {
        derivedStateOf {
            when {
                playback.phase == AudioPhase.Failed -> "Can't play"
                held != null -> formatDuration(((held ?: 0f) * (total ?: 0)).toLong())
                playback.phase == AudioPhase.Playing || playback.positionMs > 0 -> formatDuration(playback.positionMs)
                else -> total?.let(::formatDuration)
            }
        }
    }
    val progress = { held ?: if (total != null && total > 0) (playback.positionMs.toFloat() / total).coerceIn(0f, 1f) else 0f }
    val label = item.alt.ifEmpty { "audio" }
    val shape = RoundedCornerShape(26.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .cardSurface(shape)
            .clip(shape)
            .clickable(role = Role.Button, onClickLabel = if (phase == AudioPhase.Playing) "Pause" else "Play") { playback.toggle() }
            .semantics {
                contentDescription = listOfNotNull("Audio: $label", total?.let(::formatDuration)).joinToString(", ")
                stateDescription = when (phase) {
                    AudioPhase.Playing -> "Playing"
                    AudioPhase.Preparing -> "Loading"
                    AudioPhase.Failed -> "Can't play"
                    AudioPhase.Idle, AudioPhase.Paused -> "Paused"
                }
            }
            .padding(start = 8.dp, top = 8.dp, bottom = 8.dp, end = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(36.dp).keycap(CircleShape), contentAlignment = Alignment.Center) {
            if (phase == AudioPhase.Playing) {
                Icon(TroupeIcons.Pause, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(15.dp))
            } else {
                PlayGlyph(15.dp, colors.foreground, Modifier.offset(x = 1.dp))
            }
        }
        Waveform(item.url.hashCode(), progress, Modifier.weight(1f).height(26.dp).let {
            val go = { to: Float -> playback.seek()?.invoke((to * (playback.durationMs ?: 0)).toLong()) ?: Unit }
            if (playback.seek() == null) it else it.seekable(playback, taps = false, onHeld = { at -> held = at }, onSeek = go)
        })
        time?.let {
            Text(it, style = TroupeTheme.typography.numeric.copy(fontSize = 13.sp, lineHeight = 18.sp), color = colors.mutedForeground, maxLines = 1)
        }
    }
}

private const val WAVE_LEVELS = 128

/** `.wave`: 2.5dp bars 2dp apart, as many as fit. */
@Composable
private fun Waveform(seed: Int, progress: () -> Float, modifier: Modifier) {
    val colors = TroupeTheme.colors
    val levels = remember(seed) { waveformLevels(seed, WAVE_LEVELS) }
    val played = colors.foreground
    val rest = colors.mutedForeground.copy(alpha = 0.5f)
    Canvas(modifier) {
        val bar = 2.5.dp.toPx()
        val step = bar + 2.dp.toPx()
        val count = ((size.width + 2.dp.toPx()) / step).toInt().coerceAtMost(levels.size)
        val playedCount = (count * progress()).toInt()
        val radius = CornerRadius(bar / 2, bar / 2)
        for (i in 0 until count) {
            val h = size.height * levels[i]
            drawRoundRect(
                color = if (i < playedCount) played else rest,
                topLeft = Offset(i * step, (size.height - h) / 2),
                size = Size(bar, h),
                cornerRadius = radius,
            )
        }
    }
}

private val ChipShape = RoundedCornerShape(10.dp)
private val ChipLabel = 15.sp
private val TABLE_EXTENSIONS = setOf("csv", "tsv", "xls", "xlsx", "ods")

/**
 * v2 `.ichip` for a file: its name and, when known, its size. A 32dp chip; Compose widens its
 * pointer target to 48dp without changing the layout.
 */
@Composable
fun FileChip(name: String, sizeBytes: Long?, onClick: (() -> Unit)?, modifier: Modifier = Modifier) {
    val ext = name.substringAfterLast('.', "").lowercase()
    InlineChip(
        icon = if (ext in TABLE_EXTENSIONS) TroupeIcons.Grid3X3 else TroupeIcons.FileText,
        label = name,
        detail = sizeBytes?.let(::formatFileSize),
        onClick = onClick,
        onClickLabel = "Open file",
        modifier = modifier,
    )
}

/** v2 `.ichip` for a tool's output, such as "Footer canvas · 3 frames" or "dev server · :5173". */
@Composable
fun ToolChip(icon: ImageVector, label: String, detail: String?, modifier: Modifier = Modifier, onClick: (() -> Unit)? = null) {
    InlineChip(icon, label, detail, onClick, onClickLabel = "Open", modifier = modifier)
}

@Composable
private fun InlineChip(icon: ImageVector, label: String, detail: String?, onClick: (() -> Unit)?, onClickLabel: String, modifier: Modifier) {
    val colors = TroupeTheme.colors
    Row(
        modifier
            .height(32.dp)
            .cardSurface(ChipShape)
            .clip(ChipShape)
            .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClickLabel = onClickLabel, onClick = onClick) else Modifier)
            .semantics(mergeDescendants = true) { contentDescription = listOfNotNull(label, detail).joinToString(", ") }
            .padding(horizontal = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(15.dp))
        Text(
            label,
            style = TroupeTheme.typography.body.copy(fontSize = ChipLabel, lineHeight = 20.sp),
            color = colors.foreground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = false),
        )
        if (detail != null) {
            Text(detail, style = TroupeTheme.typography.numeric.copy(fontSize = 13.sp, lineHeight = 18.sp), color = colors.mutedForeground, maxLines = 1)
        }
    }
}

/**
 * v2 `.hp`: an HTML file the reply produced. A 128dp sketch of a light page, then the name,
 * "Preview" and the expand glyph. The page is always drawn light: it stands for a web page, not
 * for app chrome.
 */
@Composable
fun HtmlPreviewCard(name: String, onOpen: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Column(
        modifier
            .fillMaxWidth()
            .cardSurface(MediaShape)
            .clip(MediaShape)
            .clickable(role = Role.Button, onClickLabel = "Open preview", onClick = onOpen)
            .semantics(mergeDescendants = true) { contentDescription = "$name, Preview" },
    ) {
        PreviewSketch()
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 10.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(TroupeIcons.Monitor, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
            Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    name,
                    style = TroupeTheme.typography.body.copy(fontSize = 15.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium),
                    color = colors.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                Text("Preview", style = TroupeTheme.typography.caption.copy(fontSize = 13.sp, lineHeight = 18.sp), color = colors.mutedForeground, maxLines = 1)
            }
            Icon(TroupeIcons.Maximize2, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
        }
    }
}

@Composable
private fun PreviewSketch() {
    val page = TroupeColors.Light
    val line = page.mutedForeground.copy(alpha = 0.3f)
    Column(
        Modifier.fillMaxWidth().height(128.dp).background(page.muted).padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(7.dp),
    ) {
        listOf(0.38f, 0.75f, 0.65f).forEach { width ->
            Box(Modifier.fillMaxWidth(width).height(8.dp).clip(RoundedCornerShape(4.dp)).background(line))
        }
        Spacer(Modifier.weight(1f))
        Box(Modifier.fillMaxWidth(0.42f).height(26.dp).clip(RoundedCornerShape(6.dp)).background(page.primary))
    }
}

private val CellShape = RoundedCornerShape(10.dp)

/** The pictures of a table's cell: small tiles, since a full one would push the other columns off the screen. */
@Composable
internal fun CellPictures(items: List<ReplyMediaItem>, onOpen: (ReplyMediaItem) -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(GridGap)) {
        items.forEach { item ->
            val tile = Modifier.size(width = 120.dp, height = 90.dp).clip(CellShape)
            when {
                !isLoadableMediaUrl(item.url) -> MediaAltChip(item.alt)
                item.kind == ReplyMediaKind.Video -> Box(
                    tile
                        .background(TroupeTheme.colors.muted)
                        .clickable(role = Role.Button, onClickLabel = "Open video") { onOpen(item) }
                        .semantics { contentDescription = "Video: ${item.name}" },
                    contentAlignment = Alignment.Center,
                ) { PlayGlyph(18.dp, TroupeTheme.colors.foreground) }
                else -> when (val state = rememberMediaImage(item.url, CELL_IMAGE_PX)) {
                    is MediaImageState.Failed -> if (state.isAway) ImageTile(item, state, tile, small = true) { onOpen(item) } else MediaFailedChip(item.name, state.why)
                    else -> ImageTile(item, state, tile) { onOpen(item) }
                }
            }
        }
    }
}

/** The long edge a cell's tile asks for: 120dp on a 3x screen, and more for a wide picture it crops. */
private const val CELL_IMAGE_PX = 576
