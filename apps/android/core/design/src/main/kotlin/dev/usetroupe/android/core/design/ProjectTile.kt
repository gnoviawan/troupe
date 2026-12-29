package dev.usetroupe.android.core.design

import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.produceState
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import java.text.BreakIterator
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** How a project looks on its computer: its icon as a `data:` address, and the colour of its letter (`purple`). */
@Immutable
data class ProjectLook(val icon: String? = null, val color: String? = null)

/** Knows how the projects of the shown computer look, so a list only needs to say which project a row is. */
interface ProjectLooks {
    @Composable
    fun of(projectId: String): ProjectLook

    data object Plain : ProjectLooks {
        @Composable
        override fun of(projectId: String) = ProjectLook()
    }
}

val LocalProjectLooks = staticCompositionLocalOf<ProjectLooks> { ProjectLooks.Plain }

/**
 * The tile of a project in front of its [name]: its icon, else its first letter, in the colour
 * somebody picked for it. The letter stands until the icon is drawn and for one that cannot be.
 * The name beside it says all of it to a screen reader.
 */
@Composable
fun ProjectTile(projectId: String, name: String, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val looks = LocalProjectLooks.current
    // Another computer can have a project of the same id, and nothing of this one may stay in its row.
    val (look, picture) = key(looks, projectId) { looks.of(projectId).let { it to projectPicture(it.icon, RowTileSize) } }
    val tint = if (picture == null) colors.projectTint(look.color) else null
    RowTile(modifier.clearAndSetSemantics {}, ground = picture?.ground ?: tint ?: colors.muted) {
        if (picture != null) {
            Image(picture.image, contentDescription = null, modifier = Modifier.fillMaxSize().clip(TroupeRadii.TileShape), contentScale = ContentScale.Crop)
        } else {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(density.density, density.fontScale.coerceAtMost(LETTER_GROWS_TO))) {
                Text(
                    projectLetter(name),
                    style = TroupeTheme.typography.control,
                    color = if (tint != null) colors.projectAvatarForeground else colors.secondaryForeground,
                    maxLines = 1,
                    softWrap = false,
                )
            }
        }
    }
}

/** As far as its tile holds it. */
private const val LETTER_GROWS_TO = 1.2f

/** The first letter as a person reads it, so an emoji stays whole (`projectMonogram`, `ProjectIcon.tsx`). */
internal fun projectLetter(name: String): String {
    val trimmed = name.trim()
    if (trimmed.isEmpty()) return "?"
    val end = BreakIterator.getCharacterInstance(Locale.ROOT).run {
        setText(trimmed)
        next()
    }
    return trimmed.substring(0, if (end == BreakIterator.DONE) trimmed.length else end).uppercase(Locale.ROOT)
}

/** Blue is what every project starts with, so it says nobody picked one; so do gray and a name this app does not know. */
private fun TroupeColors.projectTint(name: String?): Color? = when (name) {
    "purple" -> projectAvatarPurple
    "green" -> projectAvatarGreen
    "yellow" -> projectAvatarYellow
    "red" -> projectAvatarRed
    "cyan" -> projectAvatarCyan
    "pink" -> projectAvatarPink
    "orange" -> projectAvatarOrange
    else -> null
}

/** An icon and what it stands on. */
internal class ProjectPicture(val image: ImageBitmap, val ground: Color)

private data class PictureOf(val icon: String, val px: Int, val dark: Boolean)

/** An icon that was drawn; [picture] is null when it cannot be. */
private class Drawn(val picture: ProjectPicture?)

/** The icons drawn last, so a list that opens again has them in its first frame. */
private val drawnIcons = LruCache<PictureOf, Drawn>(64)

/** A bad icon can take its full time, and the connection to the computer needs threads too. */
private val drawing = Dispatchers.Default.limitedParallelism(2)

@Composable
private fun projectPicture(icon: String?, size: Dp): ProjectPicture? {
    if (icon == null) return null
    val colors = TroupeTheme.colors
    val key = PictureOf(icon, with(LocalDensity.current) { size.roundToPx() }, colors.isDark)
    val drawn by produceState(drawnIcons[key], key) {
        // Kept from in there: a list that closes in between would forget what it cost.
        value = drawnIcons[key] ?: withContext(drawing) { drawnIcons[key] ?: Drawn(drawIcon(icon, key.px, colors)).also { drawnIcons.put(key, it) } }
    }
    return drawn?.picture
}

/**
 * On the tile of every row, or on the ink of the theme where nobody would see it there: a black mark
 * on nothing is common, and the dark theme's tile is nearly black.
 */
internal fun drawIcon(icon: String, px: Int, colors: TroupeColors): ProjectPicture? {
    val data = parseDataUrl(icon)?.takeIf { it.mime.startsWith("image/") } ?: return null
    val image = runCatching {
        data.bytes()?.let { if (data.mime == "image/svg+xml") drawSvgFile(it.decodeToString(), px, colors.isDark) else if (it.isSmallPicture()) decodeSampledImage(it, px) else null }
    }.getOrNull() ?: return null
    return listOf(colors.muted, colors.foreground)
        .firstOrNull { image.isSeenOn(it.compositeOver(colors.background)) }
        ?.let { ProjectPicture(image, it) }
}

/** 32 bytes can name a picture of a gigabyte, and some kinds are unpacked whole before they are made small. */
private fun ByteArray.isSmallPicture(): Boolean {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(this, 0, size, bounds)
    return maxOf(bounds.outWidth, bounds.outHeight) in 1..MAX_ICON_SIDE
}

private const val MAX_ICON_SIDE = 2048
