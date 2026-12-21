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
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.semantics.LiveRegionMode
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

/**
 * `ChatErrorNotice` in two rows (mockup `c-chat-error` notes): the message at full width with the
 * dismiss at its end, then Details on the left and Retry (or Resume chat) on the right. Details
 * open under them in a mono well capped at four lines, with Copy.
 */
@Composable
private fun TurnErrorDock(notice: ComposerNotice.TurnError, onEvent: (ComposerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxWidth()
            .hairlineBottom(colors.border)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = 16.dp, end = 10.dp, top = 10.dp, bottom = 10.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.Top) {
            NoticeMessage(colors.destructive, notice.title, notice.message, Modifier.weight(1f))
            SmallIconAction(
                icon = TroupeIcons.X,
                contentDescription = "Dismiss error",
                onClick = { onEvent(ComposerEvent.DismissError) },
                box = 24.dp,
                iconSize = 14.dp,
            )
        }
        Row(Modifier.fillMaxWidth().padding(start = 9.dp), verticalAlignment = Alignment.CenterVertically) {
            if (notice.hasDetails) {
                TextAction(if (notice.detailsOpen) "Hide details" else "Details") { onEvent(ComposerEvent.ToggleErrorDetails) }
            }
            Spacer(Modifier.weight(1f))
            DockPrimary(notice.retryLabel) { onEvent(ComposerEvent.RetryTurn) }
        }
        if (notice.detailsOpen && notice.hasDetails) ErrorDetails(notice)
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
            .padding(start = 17.dp)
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
