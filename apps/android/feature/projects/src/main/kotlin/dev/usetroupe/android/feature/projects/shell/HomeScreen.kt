package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch

/**
 * The Chats tab: the header that picks what it shows, the list, the composer and the tab bar. The
 * keyboard lifts the composer and hides the tab bar.
 *
 * [composer] is a slot: the shared composer lives in `feature/chat`, which this module does not
 * depend on, so the app fills it. With [canArchive] a row can be swiped away.
 */
@Composable
fun HomeScreen(
    scope: ScopeUi,
    home: HomeUi,
    onEvent: (ShellEvent) -> Unit,
    onAnswer: (chatId: String, requestId: String, allow: Boolean) -> Unit,
    composer: @Composable (Modifier) -> Unit,
    accountInitials: String?,
    tabBar: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    canArchive: Boolean = false,
) {
    val colors = TroupeTheme.colors
    Column(
        modifier
            .fillMaxSize()
            .background(colors.background)
            .statusBarsPadding(),
    ) {
        ScopeHeader(scope, onOpen = { onEvent(ShellEvent.OpenScope()) }) {
            HeaderAction(TroupeIcons.Search, "Search chats", onClick = { onEvent(ShellEvent.OpenSearch) })
            AvatarButton(initials = accountInitials, onClick = { onEvent(ShellEvent.OpenSettings) })
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            // Another computer's list starts at its top.
            key(scope.computer) { HomeBodyPane(home.body, canArchive, onEvent, onAnswer) }
            Box(
                Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .height(32.dp)
                    .background(Brush.verticalGradient(listOf(colors.background.copy(alpha = 0f), colors.background))),
            )
        }
        composer(
            Modifier
                .imePadding()
                .padding(start = 12.dp, end = 12.dp, top = 6.dp, bottom = 8.dp)
                .toastFloor(),
        )
        HiddenWhileTyping(tabBar)
    }
}

/** Reads the keyboard in its own scope, so Home does not recompose when it opens. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun HiddenWhileTyping(content: @Composable () -> Unit) {
    // 8dp more under the composer makes the 16dp it keeps above the keyboard in a chat.
    if (WindowInsets.isImeVisible) Spacer(Modifier.height(8.dp)) else content()
}

/** `.avatar`: the account's initials in a 30dp circle, or the User glyph. Opens Settings. */
@Composable
private fun AvatarButton(initials: String?, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    if (initials.isNullOrBlank()) {
        HeaderAction(TroupeIcons.User, "Settings", onClick)
        return
    }
    Box(
        Modifier
            .size(TroupeTouch.Floor)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = "Settings" },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .size(30.dp)
                .background(colors.muted, TroupeRadii.Full)
                .border(TroupeHairline.Thin, colors.popoverEdge, TroupeRadii.Full),
            contentAlignment = Alignment.Center,
        ) {
            // The circle does not grow with the text size, so its two letters must not either.
            val size = with(LocalDensity.current) { 12.dp.toSp() }
            Text(text = initials.take(2), style = ShellText.pill.copy(fontSize = size, lineHeight = size), color = colors.foreground, maxLines = 1)
        }
    }
}
