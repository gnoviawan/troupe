package dev.usetroupe.android.core.design

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Density
import java.text.BreakIterator
import java.util.Locale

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
    val look = LocalProjectLooks.current.of(projectId)
    val tint = colors.projectTint(look.color)
    RowTile(modifier.clearAndSetSemantics {}, ground = tint ?: colors.muted) {
        run {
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
