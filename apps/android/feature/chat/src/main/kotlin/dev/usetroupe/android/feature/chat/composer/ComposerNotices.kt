package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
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
import kotlinx.coroutines.delay

/** The notice band at the top of the card (`ComposerDock.tsx`); a failed turn is a card above it ([NoticeCard]). */
@Composable
internal fun NoticeDock(notice: ComposerNotice, onEvent: (ComposerEvent) -> Unit) {
    when (notice) {
        is ComposerNotice.TurnError -> Unit
        is ComposerNotice.Stopped -> StoppedDock(notice, onEvent)
    }
}

/** The card above the composer for a failed turn (v2 `I1`) or a usage limit (v2 `I3`); nothing for other notices. */
@Composable
internal fun NoticeCard(notice: ComposerNotice, agentName: String, onEvent: (ComposerEvent) -> Unit) {
    if (notice is ComposerNotice.TurnError) TurnErrorCard(notice, agentName, onEvent)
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

/** What the failed-turn card says and offers (v2 `I1`, `I3`). */
internal data class TurnErrorCopy(val title: String, val primary: String, val secondary: String?, val limit: Boolean)

/**
 * A usage limit is a warning with the way on (v2 `I3`): Retry once it resets, or a new chat on
 * another agent. Account switching has no call on this client, so it is not offered. Any other
 * failure is destructive, with Retry and Details (v2 `I1`).
 */
internal fun turnErrorCopy(notice: ComposerNotice.TurnError, agentName: String): TurnErrorCopy = if (notice.limitReached) {
    TurnErrorCopy(title = "$agentName limit reached", primary = notice.retryLabel, secondary = "New chat", limit = true)
} else {
    TurnErrorCopy(title = notice.title, primary = notice.retryLabel, secondary = if (notice.hasDetails) "Details" else null, limit = false)
}

private val NoticeCardShape = RoundedCornerShape(14.dp)

/**
 * v2 `.errc`: a radius-14 card on the role's 10% tint with a 30% hairline edge, the glyph and the
 * title in the role ink, the reason in `secondary-foreground`, then the one primary and a
 * secondary. The X dismisses it. Details open a mono well under the buttons, with Copy.
 */
@Composable
private fun TurnErrorCard(notice: ComposerNotice.TurnError, agentName: String, onEvent: (ComposerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val copy = turnErrorCopy(notice, agentName)
    val role = if (copy.limit) colors.warning else colors.destructive
    Column(
        Modifier
            .fillMaxWidth()
            .testTag(if (copy.limit) "limit-card" else "turn-error-card")
            .background(role.copy(alpha = 0.10f), NoticeCardShape)
            .border(0.5.dp, role.copy(alpha = 0.30f), NoticeCardShape)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = 14.dp, end = 6.dp, top = 6.dp, bottom = 12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(
                if (copy.limit) TroupeIcons.Hourglass else TroupeIcons.AlertCircle,
                contentDescription = null,
                tint = role,
                modifier = Modifier.size(16.dp),
            )
            Text(
                copy.title,
                style = type.row.copy(fontSize = 14.sp, lineHeight = 20.sp),
                fontWeight = FontWeight.Medium,
                color = role,
                modifier = Modifier.weight(1f).padding(start = 8.dp).semantics { heading() },
            )
            SmallIconAction(
                icon = TroupeIcons.X,
                contentDescription = "Dismiss error",
                onClick = { onEvent(ComposerEvent.DismissError) },
                box = 36.dp,
                iconSize = 14.dp,
            )
        }
        val reason = type.row.copy(fontSize = 14.sp, lineHeight = 20.sp)
        Text(
            notice.message,
            style = reason,
            color = colors.secondaryForeground,
            modifier = Modifier
                .padding(end = 8.dp, bottom = 10.dp)
                .weight(1f, fill = false)
                .leastHeight(text = reason)
                .heightIn(max = CardBodyMax)
                .cardScroll(),
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (notice.canRetry) CardButton(copy.primary, ComposerButtonStyle.Primary) { onEvent(ComposerEvent.RetryTurn) }
            copy.secondary?.let { label ->
                CardButton(if (!copy.limit && notice.detailsOpen) "Hide details" else label, ComposerButtonStyle.Secondary) {
                    onEvent(if (copy.limit) ComposerEvent.NewChat else ComposerEvent.ToggleErrorDetails)
                }
            }
        }
        if (!copy.limit && notice.detailsOpen && notice.hasDetails) {
            Box(Modifier.padding(top = 10.dp, end = 8.dp)) { ErrorDetails(notice) }
        }
    }
}

/** v2 `btn sm` on a card, at the 40dp touch height. */
@Composable
private fun CardButton(label: String, style: ComposerButtonStyle, onClick: () -> Unit) {
    ComposerButton(onClick = onClick, style = style, height = 40.dp, horizontalPadding = 14.dp, shape = RoundedCornerShape(10.dp)) {
        ButtonLabel(label)
    }
}

/**
 * The connection banner above the composer while the link reconnects (v2 `I2`): `connection` at
 * 15% with a 30% edge, the wifi-off glyph and what still happens. Sends wait in the command
 * journal and go out when the link is back (`CommandJournal.kt`).
 */
@Composable
internal fun ReconnectingBanner(modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Row(
        modifier
            .fillMaxWidth()
            .testTag("reconnecting-banner")
            .background(colors.connection.copy(alpha = 0.15f), NoticeCardShape)
            .border(0.5.dp, colors.connection.copy(alpha = 0.30f), NoticeCardShape)
            .semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }
            .padding(horizontal = 12.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.WifiOff, contentDescription = null, tint = colors.connection, modifier = Modifier.size(18.dp))
        Text(RECONNECTING_COPY, style = TroupeTheme.typography.row.copy(fontSize = 14.sp, lineHeight = 19.sp), color = colors.foreground)
    }
}

internal const val RECONNECTING_COPY = "Reconnecting to your computer… The agent keeps working."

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

/** What the details well shows and Copy copies: the error code, then its data. */
internal fun errorDetailsText(notice: ComposerNotice.TurnError): String =
    listOfNotNull(notice.code?.let { "Code $it" }, notice.data).joinToString("\n")

/**
 * The details well: lined up under the text, `background` fill, mono 15/24 capped at four lines
 * (96dp) then it scrolls, and Copy at the end. Copy writes the clipboard here: the notice copies
 * a diagnostic, never chat content.
 */
@Composable
private fun ErrorDetails(notice: ComposerNotice.TurnError) {
    val colors = TroupeTheme.colors
    val clipboard = LocalClipboardManager.current
    val text = errorDetailsText(notice)
    var copied by remember(text) { mutableStateOf(false) }
    LaunchedEffect(copied) {
        if (copied) {
            delay(COPIED_TICK_MS)
            copied = false
        }
    }
    Row(
        Modifier
            .fillMaxWidth()
            .background(colors.background, TroupeRadii.LgShape)
            .padding(start = 12.dp, top = 6.dp, bottom = 6.dp, end = 2.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Text(
            text,
            style = TroupeTheme.typography.code,
            color = colors.mutedForeground,
            modifier = Modifier
                .weight(1f)
                .padding(vertical = 4.dp)
                .heightIn(max = 96.dp)
                .verticalScroll(rememberScrollState()),
        )
        SmallIconAction(
            icon = if (copied) TroupeIcons.Check else TroupeIcons.Copy,
            contentDescription = if (copied) "Copied" else "Copy details",
            onClick = {
                clipboard.setText(AnnotatedString(text))
                copied = true
            },
            box = 32.dp,
            iconSize = 16.dp,
            tint = if (copied) colors.success else colors.mutedForeground,
        )
    }
}

/** How long the details' Copy shows its check. */
private const val COPIED_TICK_MS = 1500L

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
