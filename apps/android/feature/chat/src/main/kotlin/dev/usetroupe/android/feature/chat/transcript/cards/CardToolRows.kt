package dev.usetroupe.android.feature.chat.transcript.cards

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardCall
import dev.usetroupe.android.core.cards.CardHeld
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.visible
import dev.usetroupe.android.feature.chat.composer.ComposerButton
import dev.usetroupe.android.feature.chat.composer.ComposerButtonStyle
import dev.usetroupe.android.feature.chat.composer.permissionTapAllowed
import dev.usetroupe.android.feature.chat.transcript.EdgeFadeHeight
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/**
 * Under a card, where no program can draw: the tool calls that wait for the reader, those that did
 * not finish, and those that run. [needed] are the reads the card is waiting for, and [running] is
 * how many calls that a press asked for are out. [waits] says whether the reader still waits for what
 * their last press in this card does.
 */
@Composable
internal fun CardToolRows(
    held: List<CardHeld>,
    needed: List<CardCall>,
    running: Int,
    waits: () -> Boolean,
    onAgain: (CardCall) -> Unit,
    onDecide: (CardCall, allow: Boolean) -> Unit,
) {
    // One question at a time, so that one button is filled.
    val asked = held.firstOrNull { it is CardHeld.Asks }
    held.filter { it !is CardHeld.Asks || it === asked }.forEach { one ->
        key(one.call.statement) {
            when (one) {
                is CardHeld.Asks -> ToolApproval(one.call, waits, onDecide)
                is CardHeld.Declined -> CallLine { CallText("${one.call.spoken} did not run. You did not allow it.") }
                is CardHeld.Failed -> CallFailed(one, onAgain = { onAgain(one.call) })
            }
        }
    }
    // The page on screen can be a moment behind the view, and still need what just failed.
    val reading = needed.filter { call -> held.none { it.call.statement == call.statement } }
    if (running > 0 || reading.isNotEmpty()) {
        CallLine {
            TroupeSpinner(size = 14.dp)
            CallText(if (reading.isEmpty()) "Working…" else "Reading ${reading.map { it.spoken }.distinct().sorted().joinToString(", ")}…")
        }
    }
}

@Composable
private fun CallFailed(failed: CardHeld.Failed, onAgain: () -> Unit) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        CallLine {
            Icon(TroupeIcons.AlertCircle, contentDescription = null, tint = TroupeTheme.colors.destructive, modifier = Modifier.size(16.dp))
            CallText("${failed.call.spoken} did not finish. ${failed.why}")
        }
        // A press asked for a mutation, so only another press runs it again.
        if (!failed.call.mutation) CallButton("Try again", ComposerButtonStyle.Secondary, onClick = onAgain)
    }
}

@Composable
private fun CallLine(content: @Composable () -> Unit) {
    Row(
        Modifier.fillMaxWidth().semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) { content() }
}

@Composable
private fun CallText(words: String) = Text(words, style = TroupeTheme.typography.caption, color = TroupeTheme.colors.mutedForeground)

/**
 * The app's permission question for a tool that a card asks for: what runs, with what, and once. It
 * comes below the card, so it is brought into view for a reader who [waits] for it.
 */
@Composable
private fun ToolApproval(call: CardCall, waits: () -> Boolean, onDecide: (CardCall, allow: Boolean) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val args = remember(call) { argsToCheck(call) }
    var shownAt by remember(call) { mutableLongStateOf(SystemClock.uptimeMillis()) }
    val here = remember { BringIntoViewRequester() }
    var size by remember { mutableStateOf(IntSize.Zero) }
    val fade = with(LocalDensity.current) { EdgeFadeHeight.toPx() }
    LaunchedEffect(call) {
        // Laid out only after this frame.
        withFrameNanos {}
        if (!waits()) return@LaunchedEffect
        try {
            here.bringIntoView(Rect(Offset.Zero, Size(size.width.toFloat(), size.height + fade)))
        } finally {
            shownAt = SystemClock.uptimeMillis()
        }
    }
    fun decide(allow: Boolean) {
        if (permissionTapAllowed(shownAt, SystemClock.uptimeMillis())) onDecide(call, allow)
    }
    Column(
        Modifier
            .fillMaxWidth()
            .bringIntoViewRequester(here)
            .onSizeChanged { size = it }
            .testTag("card-tool-approval")
            .background(colors.card, ApprovalShape)
            .border(TroupeHairline.Regular, colors.border, ApprovalShape)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(
                "Allow ${visible(call.spoken)}?",
                style = type.body,
                fontWeight = FontWeight.Medium,
                color = colors.foreground,
                modifier = Modifier.semantics { heading() },
            )
            Text("This card wants to use a tool that can change things.", style = type.caption, color = colors.mutedForeground)
        }
        if (args.text.isNotEmpty()) {
            SelectionContainer {
                Text(
                    args.text,
                    style = type.code,
                    color = colors.secondaryForeground,
                    modifier = Modifier
                        .fillMaxWidth()
                        .testTag("card-tool-args")
                        .background(colors.muted, RoundedCornerShape(10.dp))
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                )
            }
        }
        if (!args.whole) {
            Text("That is too much to check here, so this card cannot run it.", style = type.caption, color = colors.mutedForeground)
        }
        val allow: (@Composable (Modifier) -> Unit)? =
            if (args.whole) ({ CallButton("Allow once", ComposerButtonStyle.Primary, it) { decide(true) } }) else null
        val deny: @Composable (Modifier) -> Unit = { CallButton("Don't allow", ComposerButtonStyle.Secondary, it) { decide(false) } }
        if (LocalDensity.current.fontScale > STACKED_FROM) {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                allow?.invoke(Modifier.fillMaxWidth())
                deny(Modifier.fillMaxWidth())
            }
        } else {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                allow?.invoke(Modifier.weight(1f))
                deny(Modifier.weight(1f))
            }
        }
    }
}

private val ApprovalShape = RoundedCornerShape(14.dp)

/** Two buttons side by side cut their labels above this font scale on a narrow phone. */
private const val STACKED_FROM = 1.3f

@Composable
internal fun CallButton(label: String, style: ComposerButtonStyle, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val height = (48 * LocalDensity.current.fontScale.coerceIn(1f, 1.5f)).dp
    ComposerButton(
        onClick = onClick,
        modifier = modifier.heightIn(min = 48.dp),
        style = style,
        height = height,
        horizontalPadding = 14.dp,
        shape = RoundedCornerShape(12.dp),
    ) { Text(label, style = TroupeTheme.typography.button, maxLines = 1) }
}

/**
 * The arguments as the reader checks them, a line for each. A string's own line breaks are indented
 * and the characters that show nothing or turn the text around are spelled out, so that no value
 * can pass for another argument or hide a part of itself.
 */
internal fun argsToCheck(call: CardCall): CardCall.ArgsToRead {
    val listed = call.argsToRead()
    if (!listed.whole) return CardCall.ArgsToRead(visible(listed.text), whole = false)
    val args = call.args as? JsonObject ?: return CardCall.ArgsToRead(visible(listed.text), whole = true)
    return CardCall.ArgsToRead(
        args.entries.joinToString("\n") { (name, value) -> "${visible(name).replace("\n", "\\n")}: ${visible(value.toRead()).replace("\n", "\n    ")}" },
        whole = true,
    )
}

private fun JsonElement.toRead(): String = if (this is JsonPrimitive && isString) content else toString()
