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
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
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
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow

/** The reject button: an option's id, or null to cancel the request when the agent offered no reject. */
@Immutable
data class RejectAction(val optionId: String?, val label: String)

/**
 * The decision card's ranking (mockup `approval`): one blue [primary], a [reject] of the same
 * size beside it, and every other option as a quieter line under the pair.
 */
@Immutable
data class DecisionLayout(
    val primary: PermissionChoice?,
    val reject: RejectAction,
    val quiet: List<PermissionChoice>,
)

private val PermissionKind.isAllow get() = this == PermissionKind.AllowOnce || this == PermissionKind.AllowAlways
private val PermissionKind.isReject get() = this == PermissionKind.RejectOnce || this == PermissionKind.RejectAlways

/**
 * The primary is `allow_once`, else the first allow, else the first option of another kind: the
 * narrowest grant is the one blue button. Reject is `reject_once`, else the first reject, else a
 * cancel. The rest keep the agent's order.
 */
fun decisionLayout(options: List<PermissionChoice>): DecisionLayout {
    val primary = options.firstOrNull { it.kind == PermissionKind.AllowOnce }
        ?: options.firstOrNull { it.kind.isAllow }
        ?: options.firstOrNull { !it.kind.isReject }
    val rejectOption = options.firstOrNull { it.kind == PermissionKind.RejectOnce } ?: options.firstOrNull { it.kind.isReject }
    val reject = RejectAction(rejectOption?.optionId, rejectOption?.name ?: REJECT)
    val quiet = options.filter { it != primary && it != rejectOption }
    return DecisionLayout(primary, reject, quiet)
}

/** "Always" grants ask to confirm first; other quiet options answer at once. */
fun PermissionChoice.needsConfirm(): Boolean = kind == PermissionKind.AllowAlways

/** Who is paused, as the card's second line says it. */
fun pausedLine(request: PermissionRequest): String {
    val who = request.subagent?.let { "${it.name} sub-agent" } ?: request.agentName
    return "$who is paused until you choose."
}

private const val REJECT = "Reject"

/** Taps within 400ms of a request appearing are ignored on a phone (`PermissionPrompt.tsx:33`, `:82-97`). */
const val PERMISSION_ACTIVATION_GUARD_MS = 400L

fun permissionTapAllowed(shownAtMs: Long, nowMs: Long): Boolean = nowMs - shownAtMs >= PERMISSION_ACTIVATION_GUARD_MS

internal val DecisionCardShape = RoundedCornerShape(18.dp)

/**
 * The decision card above the composer (mockup `approval`): the question with a `warning` glyph
 * (warning means it needs you), who is paused, the full tool title in mono, Reject and the one
 * primary at the same size, then quieter options. There is no dismiss: the agent waits.
 */
@Composable
internal fun PermissionPrompt(request: PermissionRequest, onEvent: (ComposerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val layout = remember(request.options) { decisionLayout(request.options) }
    val shownAt = remember(request.requestId) { SystemClock.uptimeMillis() }
    fun guarded(event: ComposerEvent) {
        if (permissionTapAllowed(shownAt, SystemClock.uptimeMillis())) onEvent(event)
    }
    Column(
        Modifier
            .fillMaxWidth()
            .testTag("decision-card")
            .decisionChrome()
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = 14.dp, end = 14.dp, top = 14.dp, bottom = 12.dp),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(request.tool.glyph(), contentDescription = null, tint = colors.warning, modifier = Modifier.size(18.dp))
            Text(
                request.tool.question,
                style = type.field.copy(lineHeight = 22.sp),
                fontWeight = FontWeight.Medium,
                color = colors.foreground,
                modifier = Modifier.weight(1f).semantics { heading() },
            )
        }
        Text(
            pausedLine(request),
            style = type.row.copy(lineHeight = 20.sp),
            color = colors.secondaryForeground,
            modifier = Modifier.padding(top = 8.dp),
        )
        Text(
            request.toolTitle,
            style = type.code.copy(fontSize = 13.sp, lineHeight = 19.sp),
            color = colors.secondaryForeground,
            modifier = Modifier
                .padding(top = 8.dp, bottom = 12.dp)
                .fillMaxWidth()
                .background(colors.muted, RoundedCornerShape(10.dp))
                .padding(horizontal = 12.dp, vertical = 10.dp),
        )
        if (request.options.isEmpty()) {
            Text(
                "The agent gave no choices. Reject keeps this action blocked.",
                style = type.row.copy(lineHeight = 20.sp),
                color = colors.mutedForeground,
                modifier = Modifier.padding(bottom = 10.dp),
            )
        }
        Row(
            Modifier.fillMaxWidth().semantics { contentDescription = "Permission options" },
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            DecisionButton(
                label = layout.reject.label,
                primary = false,
                modifier = Modifier.weight(1f),
                onClick = { guarded(ComposerEvent.RespondPermission(request.requestId, layout.reject.optionId)) },
            )
            layout.primary?.let { option ->
                DecisionButton(
                    label = option.name,
                    primary = true,
                    modifier = Modifier.weight(1f),
                    onClick = { guarded(ComposerEvent.RespondPermission(request.requestId, option.optionId)) },
                )
            }
        }
        layout.quiet.forEach { option ->
            QuietOption(option.name) {
                guarded(
                    if (option.needsConfirm()) {
                        ComposerEvent.AskAlways(request.requestId, option.optionId, option.name, request.toolTitle)
                    } else {
                        ComposerEvent.RespondPermission(request.requestId, option.optionId)
                    },
                )
            }
        }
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

private fun DecisionTool.glyph(): ImageVector = when (this) {
    DecisionTool.Command -> TroupeIcons.Terminal
    DecisionTool.Edit, DecisionTool.Delete, DecisionTool.Move -> TroupeIcons.FileEdit
    DecisionTool.Fetch -> TroupeIcons.Globe
    DecisionTool.Other -> TroupeIcons.ShieldAlert
}

/** A 48dp, radius-12 button: the primary is filled with the emboss, the other is the raised control. */
@Composable
internal fun DecisionButton(label: String, primary: Boolean, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: () -> Unit) {
    ComposerButton(
        onClick = onClick,
        style = if (primary) ComposerButtonStyle.Primary else ComposerButtonStyle.Secondary,
        height = 48.dp,
        horizontalPadding = 12.dp,
        shape = RoundedCornerShape(12.dp),
        enabled = enabled,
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
