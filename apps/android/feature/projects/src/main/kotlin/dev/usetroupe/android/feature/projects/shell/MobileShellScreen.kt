package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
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
import dev.usetroupe.android.core.design.PopoverAnchor
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * The phone app frame (`MobileWorkspaceShell` + `MobileChatShell`,
 * `layouts/workspace-layout/MobileWorkspaceShell.tsx:45-180`,
 * `components/mobile/MobileChatShell.tsx:438-508`): the 56dp header over the workspace pane, with
 * the drawer and the shell's sheets drawn above it inside the same layout.
 *
 * The pane itself is [content] — the shell owns the frame, not the chat. Every overlay is opened by
 * [ShellUiState] and closed with [ShellEvent], so the caller decides what a tap means and the
 * wiring unit maps the session layer onto the state.
 *
 * Back goes to the innermost overlay first: the drawer, the sheet and the confirm each register
 * their own handler in composition order ([MobileShellDrawerOverlay], [ShellSheetHost], then the
 * confirm), which is what Android's back dispatcher expects.
 */
@Composable
fun MobileShellScreen(
    state: ShellUiState,
    onEvent: (ShellEvent) -> Unit,
    modifier: Modifier = Modifier,
    hostPicker: @Composable BoxScope.(PopoverAnchor) -> Unit = {},
    cover: @Composable BoxScope.() -> Unit = {},
    content: @Composable BoxScope.() -> Unit = {},
) {
    val colors = TroupeTheme.colors
    Box(modifier.fillMaxSize().background(colors.background)) {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            MobileShellHeader(state = state, onEvent = onEvent)
            Box(Modifier.weight(1f).fillMaxWidth()) {
                content()
            }
        }

        MobileShellDrawerOverlay(open = state.drawerOpen, state = state, onEvent = onEvent, hostPicker = hostPicker)
        ShellSheetHost(state = state, onEvent = onEvent)

        state.confirm?.let { confirm ->
            TroupePhoneModal(
                visible = true,
                onDismissRequest = { onEvent(ShellEvent.CancelDeleteChat) },
                title = confirm.title,
                message = confirm.message,
                confirmLabel = confirm.confirmLabel,
                onConfirm = { onEvent(ShellEvent.ConfirmDeleteChat) },
                destructive = true,
            )
        }

        // A host cover (offline, pending, remote access off) hides the workspace but not the
        // toasts: the PWA's toaster sits above every screen.
        cover()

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
}

/**
 * Draws whichever sheet [ShellUiState.sheet] names, in front of the drawer. [ShellSheet.Hosts] is
 * the hosts feature's popover inside the drawer (the `hostPicker` slot), so it has no sheet here.
 */
@Composable
fun ShellSheetHost(state: ShellUiState, onEvent: (ShellEvent) -> Unit) {
    when (val sheet = state.sheet) {
        null, ShellSheet.Hosts -> Unit
        ShellSheet.More -> HeaderMoreSheet(state, onEvent)
        ShellSheet.Projects -> ProjectSwitcherSheet(state, onEvent)
        is ShellSheet.ChatActions -> ChatActionsSheet(sheet, onEvent)
    }
}
