package dev.usetroupe.android.feature.chat.composer

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeTheme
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

/**
 * The permission card (v2 `D1`): the question, the full tool title in Paper Mono on a `muted`
 * well, then Allow once (primary), Always (secondary) and Deny (ghost) on one row. The warning
 * ring says it needs you. There is no dismiss: the agent waits, and the composer under the card
 * answers in your own words.
 */
@Composable
internal fun PermissionPrompt(request: PermissionRequest, onEvent: (ComposerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val layout = remember(request.options) { decisionLayout(request.options) }
    val shownAt = remember(request.requestId) { SystemClock.uptimeMillis() }
    fun guarded(event: ComposerEvent) {
        val guardMs = if (request.tool == DecisionTool.Browser) BROWSER_TICKET_GUARD_MS else PERMISSION_ACTIVATION_GUARD_MS
        if (permissionTapAllowed(shownAt, SystemClock.uptimeMillis(), guardMs)) onEvent(event)
    }
    fun answer(option: PermissionChoice) = guarded(
        if (option.needsConfirm()) {
            ComposerEvent.AskAlways(request.requestId, option.optionId, option.name, request.toolTitle)
        } else {
            ComposerEvent.RespondPermission(request.requestId, option.optionId)
        },
    )
    Column(
        Modifier
            .fillMaxWidth()
            .testTag("decision-card")
            .decisionChrome()
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = 14.dp, end = 14.dp, top = 14.dp, bottom = 14.dp),
    ) {
        Text(
            request.tool.question,
            style = type.row.copy(fontSize = 15.sp, lineHeight = 22.sp),
            fontWeight = FontWeight.Medium,
            color = colors.foreground,
            modifier = Modifier.semantics { heading() },
        )
        askingLine(request)?.let {
            Text(it, style = type.row.copy(fontSize = 14.sp, lineHeight = 20.sp), color = colors.mutedForeground, modifier = Modifier.padding(top = 4.dp))
        }
        if (request.tool == DecisionTool.Browser) {
            Text(
                BROWSER_WHY,
                style = type.row.copy(fontSize = 14.sp, lineHeight = 20.sp),
                color = colors.mutedForeground,
                modifier = Modifier.padding(top = 4.dp, bottom = 12.dp),
            )
        } else {
            Text(
                request.toolTitle,
                style = type.code.copy(fontSize = 13.sp, lineHeight = 19.sp),
                color = colors.secondaryForeground,
                modifier = Modifier
                    .padding(top = 10.dp, bottom = 12.dp)
                    .fillMaxWidth()
                    .testTag("decision-command")
                    .background(colors.muted, RoundedCornerShape(10.dp))
                    .padding(horizontal = 12.dp, vertical = 10.dp),
            )
        }
        if (request.options.isEmpty()) {
            Text(
                "The agent gave no choices. Deny keeps this action blocked.",
                style = type.row.copy(lineHeight = 20.sp),
                color = colors.mutedForeground,
                modifier = Modifier.padding(bottom = 10.dp),
            )
        }
        if (request.tool == DecisionTool.Browser) {
            // v2 `D4`: consent asks first, so Allow is the primary and Not now the secondary.
            Row(Modifier.fillMaxWidth().semantics { contentDescription = "Permission options" }, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                layout.primary?.let { option ->
                    DecisionButton(BROWSER_ALLOW, ComposerButtonStyle.Primary, Modifier.weight(1f)) { answer(option) }
                }
                DecisionButton(BROWSER_DENY, ComposerButtonStyle.Secondary, Modifier.weight(1f)) {
                    guarded(ComposerEvent.RespondPermission(request.requestId, layout.reject.optionId))
                }
            }
            layout.always?.let { option -> QuietOption(option.name) { answer(option) } }
        } else {
            Row(
                Modifier.fillMaxWidth().semantics { contentDescription = "Permission options" },
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                layout.primary?.let { option ->
                    DecisionButton(option.name, ComposerButtonStyle.Primary, Modifier.weight(1.3f)) { answer(option) }
                }
                // v2 `D1` reads "Always": an agent's own name ("Always allow") does not fit the
                // secondary at 412dp, and the confirm that follows names the full scope.
                layout.always?.let { option ->
                    DecisionButton(ALWAYS_LABEL, ComposerButtonStyle.Secondary, Modifier.weight(1f)) { answer(option) }
                }
                // `1.3fr 1fr auto`: Deny takes its label's width, or the row when it stands alone.
                val rejectWidth = if (layout.primary == null && layout.always == null) Modifier.weight(1f) else Modifier
                DecisionButton(layout.reject.label, ComposerButtonStyle.Ghost, rejectWidth.widthIn(min = 72.dp)) {
                    guarded(ComposerEvent.RespondPermission(request.requestId, layout.reject.optionId))
                }
            }
        }
        layout.quiet.forEach { option -> QuietOption(option.name) { answer(option) } }
    }
}

/** The card chrome shared by decisions: `card`, radius 18, the large shadow and a `warning`/35% ring. */
@Composable
internal fun Modifier.decisionChrome(): Modifier {
    val colors = TroupeTheme.colors
    return this
        .troupeShadow(TroupeTheme.shadows.lg, DecisionCardShape, fill = colors.card)
        .border(1.dp, colors.warning.copy(alpha = 0.35f), DecisionCardShape)
}

/** A 44dp, radius-12 decision button in [style]. */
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
        horizontalPadding = 14.dp,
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
