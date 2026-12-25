package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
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
 * Each sheet and the confirm register their own back handler, innermost last.
 */
@Composable
fun BoxScope.ShellOverlays(
    state: ShellUiState,
    onEvent: (ShellEvent) -> Unit,
) {
    SheetHost(state.sheet) { sheet ->
        when (sheet) {
            is ShellSheet.Projects -> ProjectsSheet(sheet = sheet, state = state, onEvent = onEvent)
            ShellSheet.Computers -> ComputersSheet(state = state, onEvent = onEvent)
            is ShellSheet.ChatActions -> ChatActionsSheet(
                sheet = sheet,
                chat = state.chats.firstOrNull { it.id == sheet.chatId },
                onEvent = onEvent,
            )
            is ShellSheet.ChatMenu -> ChatMenu(sheet, onEvent)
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
