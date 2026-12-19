package dev.usetroupe.android.feature.chat.composer

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow

/** How an approval option is drawn (`PermissionPrompt.tsx:122-152`). */
enum class PermissionButtonKind { PrimaryAllow, SecondaryAllow, Other, Reject }

/** The approval's buttons in order: allow options, then the rest, then reject options. */
@androidx.compose.runtime.Immutable
data class PermissionLayout(
    val buttons: List<Pair<PermissionChoice, PermissionButtonKind>>,
    /** No reject option: a ghost `Cancel request` that sends no option id. */
    val showCancel: Boolean,
    /** The footnote shows only when a reject option exists. */
    val showFooter: Boolean,
)

private val PermissionKind.isAllow get() = this == PermissionKind.AllowOnce || this == PermissionKind.AllowAlways
private val PermissionKind.isReject get() = this == PermissionKind.RejectOnce || this == PermissionKind.RejectAlways

fun permissionLayout(options: List<PermissionChoice>): PermissionLayout {
    val allows = options.filter { it.kind.isAllow }
    val rejects = options.filter { it.kind.isReject }
    val others = options.filter { !it.kind.isAllow && !it.kind.isReject }
    // The primary is `allow_once` when offered, else the first allow option.
    val primary = allows.firstOrNull { it.kind == PermissionKind.AllowOnce } ?: allows.firstOrNull()
    val buttons = allows.map { it to if (it == primary) PermissionButtonKind.PrimaryAllow else PermissionButtonKind.SecondaryAllow } +
        others.map { it to PermissionButtonKind.Other } +
        rejects.map { it to PermissionButtonKind.Reject }
    return PermissionLayout(buttons, showCancel = rejects.isEmpty(), showFooter = rejects.isNotEmpty())
}

/** Taps within 400ms of a request appearing are ignored on a phone (`PermissionPrompt.tsx:33`, `:82-97`). */
const val PERMISSION_ACTIVATION_GUARD_MS = 400L

fun permissionTapAllowed(shownAtMs: Long, nowMs: Long): Boolean = nowMs - shownAtMs >= PERMISSION_ACTIVATION_GUARD_MS

/**
 * The tool approval (`PermissionPrompt.tsx`). [embedded]: inside the composer card, a
 * `warning`/3.5% band with a `warning`/20 hairline under it. Standalone: a radius-16 `card` with a
 * `warning`/25 edge. There is no dismiss: the agent waits until an option is picked.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun PermissionPrompt(request: PermissionRequest, onEvent: (ComposerEvent) -> Unit, embedded: Boolean) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val layout = remember(request.options) { permissionLayout(request.options) }
    val shownAt = remember(request.requestId) { SystemClock.uptimeMillis() }
    fun choose(optionId: String?) {
        if (!permissionTapAllowed(shownAt, SystemClock.uptimeMillis())) return
        onEvent(ComposerEvent.RespondPermission(request.requestId, optionId))
    }
    val chrome = if (embedded) {
        Modifier
            .background(colors.warning.copy(alpha = 0.035f))
            .drawBehind {
                val stroke = 1.dp.toPx()
                drawLine(colors.warning.copy(alpha = 0.20f), Offset(0f, size.height - stroke / 2f), Offset(size.width, size.height - stroke / 2f), stroke)
            }
    } else {
        Modifier
            .troupeShadow(TroupeTheme.shadows.sm, TroupeRadii.XxlShape, fill = colors.card)
            .border(1.dp, colors.warning.copy(alpha = 0.25f), TroupeRadii.XxlShape)
    }
    Column(chrome.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Box(
                Modifier
                    .padding(top = 2.dp)
                    .size(24.dp)
                    .background(colors.warning.copy(alpha = 0.15f), TroupeRadii.MdShape)
                    .border(1.dp, colors.warning.copy(alpha = 0.30f), TroupeRadii.MdShape),
                contentAlignment = Alignment.Center,
            ) {
                Icon(TroupeIcons.ShieldAlert, contentDescription = null, tint = colors.warning, modifier = Modifier.size(13.dp))
            }
            Column(Modifier.weight(1f)) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        "Approval needed",
                        style = type.row.copy(lineHeight = 20.sp),
                        fontWeight = FontWeight.SemiBold,
                        color = colors.foreground,
                        modifier = Modifier.semantics { heading() },
                    )
                    request.subagent?.let { child ->
                        Text("·", style = type.row.copy(lineHeight = 20.sp), color = colors.mutedForeground)
                        Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                            AgentGlyph(size = 14.dp)
                            Text(child.title, style = type.row.copy(lineHeight = 20.sp), color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                }
                PermissionBody(request)
            }
        }
        if (request.options.isEmpty()) {
            Text(
                "The agent provided no choices. Cancel the request to keep this action blocked.",
                style = type.body.copy(lineHeight = 24.4.sp),
                color = colors.mutedForeground,
                modifier = Modifier.padding(start = 32.dp, top = 8.dp),
            )
        }
        FlowRow(
            Modifier
                .padding(top = 10.dp)
                .semantics { contentDescription = "Permission options" },
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            layout.buttons.forEach { (option, kind) -> OptionButton(option.name, kind) { choose(option.optionId) } }
            if (layout.showCancel) {
                ComposerButton(
                    onClick = { choose(null) },
                    style = ComposerButtonStyle.Ghost,
                    horizontalPadding = 10.dp,
                    contentColor = colors.mutedForeground,
                ) {
                    Icon(TroupeIcons.ShieldAlert, contentDescription = null, modifier = Modifier.size(16.dp))
                    ButtonLabel("Cancel request")
                }
            }
        }
        if (layout.showFooter) {
            Text(
                "Choose an option to resume the agent. This request stays here until you respond.",
                style = type.caption.copy(lineHeight = 18.75.sp),
                color = colors.mutedForeground,
                modifier = Modifier.padding(top = 8.dp),
            )
        }
    }
}

/** The sentence with the tool chip inline: words flow, the chip wraps as one piece. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun PermissionBody(request: PermissionRequest) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.body.copy(lineHeight = 24.4.sp)
    val child = request.subagent
    val lead = if (child != null) "${child.name} sub-agent wants to run" else "The agent is waiting for permission to run"
    val tail = if (child?.inWorktree == true) " in its worktree." else "."
    val words = lead.split(' ')
    FlowRow(
        Modifier
            .padding(top = 2.dp)
            .semantics(mergeDescendants = true) {},
    ) {
        words.forEach { word -> Text("$word ", style = style, color = colors.mutedForeground, modifier = Modifier.align(Alignment.CenterVertically)) }
        Text(
            request.toolTitle,
            style = TroupeTheme.typography.code,
            color = colors.foreground,
            modifier = Modifier
                .align(Alignment.CenterVertically)
                .background(colors.muted.copy(alpha = 0.6f), TroupeRadii.SmShape)
                .border(1.dp, colors.border.copy(alpha = 0.5f), TroupeRadii.SmShape)
                .padding(horizontal = 6.dp, vertical = 2.dp),
        )
        tail.split(' ').filter { it.isNotEmpty() }.forEach { word ->
            Text(" $word", style = style, color = colors.mutedForeground, modifier = Modifier.align(Alignment.CenterVertically))
        }
    }
}

/**
 * An option button on a phone: 44dp, radius 8, 12dp sides, 15 medium, a 16dp shield. Primary
 * allow is filled; other allows sit on `secondary`/30 with the control edge; rejects are muted.
 */
@Composable
private fun OptionButton(label: String, kind: PermissionButtonKind, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val icon = when (kind) {
        PermissionButtonKind.PrimaryAllow, PermissionButtonKind.SecondaryAllow -> TroupeIcons.ShieldCheck
        PermissionButtonKind.Reject -> TroupeIcons.ShieldAlert
        PermissionButtonKind.Other -> null
    }
    val style = if (kind == PermissionButtonKind.PrimaryAllow) ComposerButtonStyle.Primary else ComposerButtonStyle.Secondary
    ComposerButton(
        onClick = onClick,
        style = style,
        fill = when (kind) {
            PermissionButtonKind.SecondaryAllow, PermissionButtonKind.Other -> colors.secondary.copy(alpha = 0.3f)
            else -> null
        },
        contentColor = if (kind == PermissionButtonKind.Reject) colors.mutedForeground else null,
        contentDescription = label,
    ) {
        if (icon != null) Icon(icon, contentDescription = null, modifier = Modifier.size(16.dp))
        ButtonLabel(label)
    }
}
