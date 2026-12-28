package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom

/** The notice band at the top of the card (`ComposerDock.tsx`); a failed turn is a tray of its own ([FailureTray]). */
@Composable
internal fun NoticeDock(notice: ComposerNotice, onEvent: (ComposerEvent) -> Unit) {
    when (notice) {
        is ComposerNotice.TurnError -> Unit
        is ComposerNotice.Limit -> LimitTray(notice, onEvent)
        is ComposerNotice.Stopped -> StoppedDock(notice, onEvent)
    }
}

/**
 * `ComposerDock`: padding 10 / 10 / 10 / 16, gap 10, a 0.5dp `border` hairline under it. The row
 * holds the message and the actions, primary last.
 */
@Composable
private fun ComposerDock(
    dot: Color,
    title: String,
    body: String,
    actions: @Composable () -> Unit,
) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .hairlineBottom(colors.border)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = 16.dp, end = 10.dp, top = 10.dp, bottom = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        NoticeMessage(dot, title, body, Modifier.weight(1f))
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            actions()
        }
    }
}

/** The 7dp status dot, then the title in `foreground` medium and the body in `muted-foreground`, 15/20. */
@Composable
private fun NoticeMessage(dot: Color, title: String, body: String, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Box(Modifier.height(20.dp), contentAlignment = Alignment.Center) {
            Box(Modifier.size(7.dp).background(dot, TroupeRadii.Full))
        }
        Text(
            buildAnnotatedString {
                withStyle(SpanStyle(color = colors.foreground, fontWeight = FontWeight.Medium)) { append(title) }
                append(" ")
                append(body)
            },
            style = TroupeTheme.typography.row.copy(lineHeight = 20.sp),
            color = colors.mutedForeground,
        )
    }
}

/** `ChatStoppedNotice`: a warning dot, `New chat`, then `Resume chat` (or `Sign in`). */
@Composable
private fun StoppedDock(notice: ComposerNotice.Stopped, onEvent: (ComposerEvent) -> Unit) {
    ComposerDock(
        dot = TroupeTheme.colors.warning,
        title = "This chat stopped.",
        body = notice.reason,
        actions = {
            if (notice.showNewChat) TextAction("New chat") { onEvent(ComposerEvent.NewChat) }
            DockPrimary(notice.primaryLabel) { onEvent(ComposerEvent.ResumeChat) }
        },
    )
}

/** `COMPOSER_DOCK_TEXT_ACTION_CLASS`: ghost xs, 28dp, 8dp sides, muted medium. */
@Composable
private fun TextAction(label: String, onClick: () -> Unit) {
    ComposerButton(
        onClick = onClick,
        style = ComposerButtonStyle.Quiet,
        height = 28.dp,
        horizontalPadding = 8.dp,
        shape = TroupeRadii.MdShape,
    ) { ButtonLabel(label) }
}

/** Default xs: 28dp, 12dp sides, radius 6. */
@Composable
private fun DockPrimary(label: String, onClick: () -> Unit) {
    ComposerButton(
        onClick = onClick,
        style = ComposerButtonStyle.Primary,
        height = 28.dp,
        horizontalPadding = 12.dp,
        shape = TroupeRadii.MdShape,
    ) { ButtonLabel(label) }
}
