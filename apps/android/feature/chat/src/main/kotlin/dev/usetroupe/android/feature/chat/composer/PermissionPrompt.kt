package dev.usetroupe.android.feature.chat.composer

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.troupeShadow

/** The reject button: an option's id, or null to cancel the request when the agent offered no reject. */
@Immutable
data class RejectAction(val optionId: String?, val label: String)

/**
 * The decision card's buttons (v2 `D1`): one blue [primary], the standing grant [always] as the
 * secondary, [reject] as the ghost, all on one row; any other option is a quieter line under it.
 */
@Immutable
data class DecisionLayout(
    val primary: PermissionChoice?,
    val always: PermissionChoice?,
    val reject: RejectAction,
    val quiet: List<PermissionChoice>,
)

private val PermissionKind.isAllow get() = this == PermissionKind.AllowOnce || this == PermissionKind.AllowAlways
private val PermissionKind.isReject get() = this == PermissionKind.RejectOnce || this == PermissionKind.RejectAlways

/**
 * The primary is `allow_once`, else the first allow, else the first option of another kind: the
 * narrowest grant is the one blue button. Always is the first `allow_always` left over. Reject is
 * `reject_once`, else the first reject, else a cancel. The rest keep the agent's order.
 */
fun decisionLayout(options: List<PermissionChoice>): DecisionLayout {
    val primary = options.firstOrNull { it.kind == PermissionKind.AllowOnce }
        ?: options.firstOrNull { it.kind.isAllow }
        ?: options.firstOrNull { !it.kind.isReject }
    val always = options.firstOrNull { it != primary && it.kind == PermissionKind.AllowAlways }
    val rejectOption = options.firstOrNull { it.kind == PermissionKind.RejectOnce } ?: options.firstOrNull { it.kind.isReject }
    val reject = RejectAction(rejectOption?.optionId, rejectOption?.name ?: REJECT)
    val quiet = options.filter { it != primary && it != always && it != rejectOption }
    return DecisionLayout(primary, always, reject, quiet)
}

/** "Always" grants ask to confirm first; other options answer at once. */
fun PermissionChoice.needsConfirm(): Boolean = kind == PermissionKind.AllowAlways

/** A sub-agent's request says who asks; the chat's own agent needs no line. */
fun askingLine(request: PermissionRequest): String? = request.subagent?.let { "${it.name} sub-agent asks" }

private const val REJECT = "Deny"
private const val BROWSER_ALLOW = "Allow"
private const val BROWSER_DENY = "Not now"

/** The secondary's label on the permission card (v2 `D1`). */
internal const val ALWAYS_LABEL = "Always"
private const val BROWSER_WHY = "The agent can see and click in this browser while the chat runs. You can close it any time."

/** Taps within 400ms of a request appearing are ignored on a phone (`PermissionPrompt.tsx:33`, `:82-97`). */
const val PERMISSION_ACTIVATION_GUARD_MS = 400L

/** The host refuses a browser-ticket answer sooner than 750ms after the card shows (`acp/host_ticket.rs:35`). */
const val BROWSER_TICKET_GUARD_MS = 750L

fun permissionTapAllowed(shownAtMs: Long, nowMs: Long, guardMs: Long = PERMISSION_ACTIVATION_GUARD_MS): Boolean = nowMs - shownAtMs >= guardMs

internal val DecisionCardShape = RoundedCornerShape(18.dp)

/** A command shows six lines of 13/19 type; the rest scrolls. */
private const val COMMAND_LINES = 6

/**
 * The permission card (v2 `D1`): the question, the tool title in Paper Mono on a `muted` well that
 * scrolls past six lines, "Show all" when there is more, then [PermissionButtons]. The warning
 * ring says it needs you. There is no dismiss: the agent waits, and the composer under the card
 * answers in your own words.
 */
@Composable
internal fun PermissionPrompt(request: PermissionRequest, onEvent: (ComposerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val quiet = type.row.copy(fontSize = 14.sp, lineHeight = 20.sp)
    val browser = request.tool == DecisionTool.Browser
    val code = type.code.copy(fontSize = 13.sp, lineHeight = 19.sp)
    val commandMax = with(LocalDensity.current) { (lineOf(code) * COMMAND_LINES).toDp() } + 20.dp
    DecisionCard(
        tag = "decision-card",
        bodyMax = if (browser) CardBodyMax else commandMax,
        title = {
            Text(
                request.tool.question,
                style = type.row.copy(fontSize = 15.sp, lineHeight = 22.sp),
                fontWeight = FontWeight.Medium,
                color = colors.foreground,
                modifier = Modifier.semantics { heading() },
            )
        },
        note = {
            Column {
                askingLine(request)?.let { Text(it, style = quiet, color = colors.mutedForeground, modifier = Modifier.padding(top = 4.dp)) }
                if (request.options.isEmpty()) {
                    Text(
                        "The agent gave no choices. Deny keeps this action blocked.",
                        style = quiet,
                        color = colors.mutedForeground,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
            }
        },
        more = {
            if (!browser) {
                ComposerButton(
                    onClick = { onEvent(ComposerEvent.ShowCommand(request.requestId)) },
                    style = ComposerButtonStyle.Quiet,
                    horizontalPadding = 8.dp,
                    contentColor = colors.secondaryForeground,
                    modifier = Modifier.testTag("decision-show-all"),
                ) {
                    Icon(TroupeIcons.Maximize2, contentDescription = null, modifier = Modifier.size(16.dp))
                    ButtonLabel(showAllLabel(request.toolTitle))
                }
            }
        },
        buttons = { PermissionButtons(request, onEvent) },
    ) {
        if (browser) {
            Text(BROWSER_WHY, style = quiet, color = colors.mutedForeground, modifier = Modifier.cardScroll())
        } else {
            Text(
                request.toolTitle,
                style = code,
                color = colors.secondaryForeground,
                modifier = Modifier
                    .fillMaxWidth()
                    .testTag("decision-command")
                    .background(colors.muted, RoundedCornerShape(10.dp))
                    .cardScroll()
                    .padding(horizontal = 12.dp, vertical = 10.dp),
            )
        }
    }
}

/** "Show all 37 lines", or "Show it all" for one long line. */
internal fun showAllLabel(command: String): String {
    val lines = command.count { it == '\n' } + 1
    return if (lines > 1) "Show all $lines lines" else "Show it all"
}

/**
 * Allow once (primary), Always (secondary) and Deny (ghost), then any other option on a quieter
 * line. A tap right after they appear is ignored, so a double tap never answers. More options than
 * the screen has room for scroll.
 */
@Composable
internal fun PermissionButtons(request: PermissionRequest, onEvent: (ComposerEvent) -> Unit) {
    val layout = remember(request.options) { decisionLayout(request.options) }
    val shownAt = remember(request.requestId) { SystemClock.uptimeMillis() }
    val browser = request.tool == DecisionTool.Browser
    fun guarded(event: ComposerEvent) {
        val guardMs = if (browser) BROWSER_TICKET_GUARD_MS else PERMISSION_ACTIVATION_GUARD_MS
        if (permissionTapAllowed(shownAt, SystemClock.uptimeMillis(), guardMs)) onEvent(event)
    }
    fun answer(option: PermissionChoice) = guarded(
        if (option.needsConfirm()) {
            ComposerEvent.AskAlways(request.requestId, option.optionId, option.name, request.toolTitle)
        } else {
            ComposerEvent.RespondPermission(request.requestId, option.optionId)
        },
    )
    // v2 `D4`: consent asks first, so Allow is the primary, Not now the secondary, and the standing grant is quiet.
    val quiet = if (browser) listOfNotNull(layout.always) + layout.quiet else layout.quiet
    Column(if (quiet.isEmpty()) Modifier else Modifier.verticalScroll(rememberScrollState())) {
        DecisionButtons(Modifier.semantics { contentDescription = "Permission options" }) {
            layout.primary?.let { DecisionButton(if (browser) BROWSER_ALLOW else it.name, ComposerButtonStyle.Primary) { answer(it) } }
            // v2 `D1` reads "Always": an agent's own name ("Always allow") does not fit the
            // secondary at 412dp, and the confirm that follows names the full scope.
            layout.always?.takeIf { !browser }?.let { DecisionButton(ALWAYS_LABEL, ComposerButtonStyle.Secondary) { answer(it) } }
            DecisionButton(
                if (browser) BROWSER_DENY else layout.reject.label,
                if (browser) ComposerButtonStyle.Secondary else ComposerButtonStyle.Ghost,
            ) { guarded(ComposerEvent.RespondPermission(request.requestId, layout.reject.optionId)) }
        }
        quiet.forEach { option -> QuietOption(option.name) { answer(option) } }
    }
}

/** The whole command with line numbers, over the same buttons. */
@Composable
internal fun CommandSheet(request: PermissionRequest, onEvent: (ComposerEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ComposerEvent.CloseSheet) },
        title = request.tool.question,
        bodyPadding = PaddingValues(horizontal = 20.dp, vertical = 4.dp),
        footer = { PermissionButtons(request, onEvent) },
    ) {
        NumberedLines(request.toolTitle)
    }
}

/** One text, so it reads and wraps as the command does; each number is drawn beside its line's first row. */
@Composable
private fun NumberedLines(text: String) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.code.copy(fontSize = 13.sp, lineHeight = 20.sp)
    val starts = remember(text) { listOf(0) + text.indices.filter { text[it] == '\n' }.map { it + 1 } }
    val measurer = rememberTextMeasurer()
    val gutter = remember(starts, style, measurer) { measurer.measure("${starts.size}", style).size.width }
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    Text(
        text,
        style = style,
        color = colors.foreground,
        onTextLayout = { layout = it },
        modifier = Modifier
            .fillMaxWidth()
            .testTag("command-lines")
            .drawWithCache {
                val numbers = starts.indices.map { measurer.measure("${it + 1}", style.copy(color = colors.mutedForeground)) }
                onDrawBehind {
                    // A new text is laid out before it is drawn, but this block can still hold the old one's starts.
                    val lines = layout?.takeIf { it.layoutInput.text.text == text } ?: return@onDrawBehind
                    numbers.forEachIndexed { i, number ->
                        drawText(number, topLeft = Offset((gutter - number.size.width).toFloat(), lines.getLineTop(lines.getLineForOffset(starts[i]))))
                    }
                }
            }
            .padding(start = with(LocalDensity.current) { gutter.toDp() } + 14.dp),
    )
}

/** The card chrome shared by decisions: `card`, radius 18, the large shadow and a `warning`/35% ring. */
@Composable
internal fun Modifier.decisionChrome(): Modifier {
    val colors = TroupeTheme.colors
    return this
        .troupeShadow(TroupeTheme.shadows.lg, DecisionCardShape, fill = colors.card)
        .border(1.dp, colors.warning.copy(alpha = 0.35f), DecisionCardShape)
}

/** A 44dp, radius-12 decision button in [style]; its 14dp sides may shrink to 8dp before the row wraps. */
@Composable
internal fun DecisionButton(
    label: String,
    style: ComposerButtonStyle,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    ComposerButton(
        onClick = onClick,
        style = style,
        height = 44.dp,
        horizontalPadding = 8.dp,
        shape = RoundedCornerShape(12.dp),
        enabled = enabled,
        contentColor = if (style == ComposerButtonStyle.Ghost) TroupeTheme.colors.foreground else null,
        contentDescription = label,
        modifier = modifier,
    ) { ButtonLabel(label) }
}

@Composable
private fun QuietOption(label: String, onClick: () -> Unit) {
    ComposerButton(
        onClick = onClick,
        style = ComposerButtonStyle.Quiet,
        height = 44.dp,
        shape = RoundedCornerShape(12.dp),
        contentColor = TroupeTheme.colors.secondaryForeground,
        contentDescription = label,
        modifier = Modifier.fillMaxWidth().padding(top = 6.dp).heightIn(min = 44.dp),
    ) {
        Text(
            label,
            style = TroupeTheme.typography.row,
            fontWeight = FontWeight.Medium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
    }
}
