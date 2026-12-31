package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.layout.LocalPinnableContainer
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalProseStreaming

/** The sheets the cards of one screen hold open, the last opened on top. */
@Stable
internal class CardSheets {
    val entries = mutableStateListOf<CardSheetEntry>()
}

@Stable
internal class CardSheetEntry {
    /** Null while it closes. */
    var sheet by mutableStateOf<CardSheetFace?>(null)
}

internal class CardSheetFace(val title: String, val streaming: Boolean, val onClose: () -> Unit, val content: @Composable ColumnScope.() -> Unit)

internal val LocalCardSheets = staticCompositionLocalOf<CardSheets?> { null }

/**
 * Shows [content] in a bottom sheet over the chat while [open]: a card's list of choices, calendar,
 * popover or dialog. Call it from the drawing that opens it. The row stays in the list as long as
 * its sheet is open, however far the transcript moves on.
 */
@Composable
internal fun CardSheet(open: Boolean, title: String, onClose: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val sheets = LocalCardSheets.current ?: return
    val entry = remember { CardSheetEntry() }
    val streaming = LocalProseStreaming.current
    SideEffect { entry.sheet = if (open) CardSheetFace(title, streaming, onClose, content) else null }
    DisposableEffect(sheets) { onDispose { sheets.entries.remove(entry) } }
    if (open) {
        val row = LocalPinnableContainer.current
        DisposableEffect(sheets, row) {
            if (entry !in sheets.entries) sheets.entries.add(entry)
            val pin = row?.pin()
            onDispose { pin?.release() }
        }
    }
}

/** Draws [sheets] over the screen: call it last in the screen's full-size box. */
@Composable
internal fun CardSheetLayer(sheets: CardSheets) {
    val colors = TroupeTheme.colors
    val ink = CardInk(colors.popoverForeground, colors.mutedForeground, colors.popover)
    sheets.entries.forEach { entry ->
        key(entry) {
            SheetHost(entry.sheet) { face ->
                TroupeMobileSheet(visible = true, onDismissRequest = face.onClose, title = face.title) {
                    CompositionLocalProvider(LocalProseStreaming provides face.streaming) {
                        WithCardInk(ink) { face.content(this@TroupeMobileSheet) }
                    }
                }
            }
        }
    }
}
