package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color

/** What a reply's markdown can ask for. The transcript screen provides it. */
@Immutable
class MarkdownActions(
    val onCopy: (String) -> Unit = {},
    /** Saves a code block or table as a file; null hides the Download buttons (this app saves no files yet). */
    val onDownload: ((fileName: String, content: String) -> Unit)? = null,
    /** An `https://` link or chip: the screen confirms before it opens. */
    val onExternalLink: (String) -> Unit = {},
    val onFilePath: (path: String, line: Int?) -> Unit = { _, _ -> },
    val onImage: (urls: List<String>, index: Int) -> Unit = { _, _ -> },
    val onFullscreenTable: (MdTable) -> Unit = {},
)

val LocalMarkdownActions = staticCompositionLocalOf { MarkdownActions() }

/** True while the reply streams: code and table buttons are disabled. */
internal val LocalProseStreaming = compositionLocalOf { false }

/** Text colour of prose; a blockquote switches it to muted. */
internal val LocalProseColor = compositionLocalOf { Color.Unspecified }

/**
 * Draws a reply image. The default is the alt chip (`MediaAltChip`) the PWA shows while a file
 * loads; the wiring unit can provide a loader-backed one.
 */
val LocalMarkdownImage = staticCompositionLocalOf<@Composable (image: MdImage, onClick: () -> Unit) -> Unit> {
    { image, onClick -> MediaAltChip(image.alt, onClick = onClick) }
}
