package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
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
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom

/** The notice band at the top of the card: one at a time (`ComposerDock.tsx`). */
@Composable
internal fun NoticeDock(notice: ComposerNotice, onEvent: (ComposerEvent) -> Unit) {
    when (notice) {
        is ComposerNotice.TurnError -> TurnErrorDock(notice, onEvent)
        is ComposerNotice.Stopped -> StoppedDock(notice, onEvent)
    }
}

/**
 * `ComposerDock`: padding 10 / 10 / 10 / 16, gap 10, a 0.5dp `border` hairline under it. The row
 * holds the message (a 7dp status dot, then the title in `foreground` medium and the body in
 * `muted-foreground`, 15/20) and the actions, primary last.
 */
@Composable
private fun ComposerDock(
    dot: Color,
    title: String,
    body: String,
    actions: @Composable () -> Unit,
    details: (@Composable () -> Unit)? = null,
) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxWidth()
            .hairlineBottom(colors.border)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = 16.dp, end = 10.dp, top = 10.dp, bottom = 10.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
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
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                actions()
            }
        }
        details?.invoke()
    }
}

/** `ChatErrorNotice`: Details / Hide details, Retry (or Resume chat), and a 24dp dismiss. */
@Composable
private fun TurnErrorDock(notice: ComposerNotice.TurnError, onEvent: (ComposerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val detailsWell: @Composable () -> Unit = { ErrorDetails(notice) }
    ComposerDock(
        dot = colors.destructive,
        title = notice.title,
        body = notice.message,
        actions = {
            if (notice.hasDetails) {
                TextAction(if (notice.detailsOpen) "Hide details" else "Details") { onEvent(ComposerEvent.ToggleErrorDetails) }
            }
            DockPrimary(notice.retryLabel) { onEvent(ComposerEvent.RetryTurn) }
            SmallIconAction(
                icon = TroupeIcons.X,
                contentDescription = "Dismiss error",
                onClick = { onEvent(ComposerEvent.DismissError) },
                box = 24.dp,
                iconSize = 12.dp,
            )
        },
        details = if (notice.detailsOpen && notice.hasDetails) detailsWell else null,
    )
}

/** The details well: lined up under the text, `background` fill, mono 15/24, 160dp max then scrolls. */
@Composable
private fun ErrorDetails(notice: ComposerNotice.TurnError) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .padding(start = 17.dp)
            .fillMaxWidth()
            .background(colors.background, TroupeRadii.LgShape)
            .padding(horizontal = 12.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        val mono = TroupeTheme.typography.code
        notice.code?.let { Text("Code $it", style = mono, color = colors.mutedForeground) }
        notice.data?.let {
            Text(
                it,
                style = mono,
                color = colors.mutedForeground,
                modifier = Modifier.heightIn(max = 160.dp).verticalScroll(rememberScrollState()),
            )
        }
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
