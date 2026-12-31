package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.sheet.SheetHost

/**
 * Everything the shell draws over a tab: the sheet [ShellUiState.sheet] names, the delete confirm,
 * the toast and the TalkBack announcement. Place it last in the screen's full-size Box.
 * Each sheet and the confirm register their own back handler, innermost last. [changes] is for [ScopeSheet].
 */
@Composable
fun BoxScope.ShellOverlays(
    state: ShellUiState,
    onEvent: (ShellEvent) -> Unit,
    changes: @Composable () -> Map<String, DiffStat> = { emptyMap() },
) {
    SheetHost(state.sheet) { sheet ->
        when (sheet) {
            is ShellSheet.Scope -> ScopeSheet(sheet, withOldRows(state), onEvent, changes)
            is ShellSheet.ChatMenu -> ChatMenuSheet(sheet, whileOpen(state), onEvent)
        }
    }

    SheetHost(state.confirm) { confirm -> DeleteChatSheet(confirm, onEvent) }

    ShellToastHost(state.toast, onEvent)

    state.announcement?.let { text ->
        Text(
            text = text,
            color = Color.Transparent,
            fontSize = 1.sp,
            maxLines = 1,
            modifier = Modifier
                .align(Alignment.BottomStart)
                .size(width = 1.dp, height = 1.dp)
                .semantics { liveRegion = LiveRegionMode.Polite },
        )
    }
}

/** A tap on another computer closes the sheet; its rows stay the ones of the computer before until it is gone. */
@Composable
private fun withOldRows(state: ShellUiState): ShellUiState {
    val open = whileOpen(state)
    if (open.host?.id == state.host?.id) return state
    return state.copy(projects = open.projects, chats = open.chats, loaded = open.loaded, filter = open.filter)
}

/** [state] as it was when its sheet closed, so a row that was tapped does not turn into its opposite on the way out. */
@Composable
private fun whileOpen(state: ShellUiState): ShellUiState {
    val last = remember { arrayOf(state) }
    if (state.sheet != null) last[0] = state
    return last[0]
}
