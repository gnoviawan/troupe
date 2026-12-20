package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeShadow
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.core.design.troupeShadow

/**
 * Home's one-line composer (`.qcmp`): + opens New chat with the draft, then the field, the agent
 * chip (also New chat, where the agent is picked) and Start chat, the screen's one primary action.
 * Nothing is created until Send.
 */
@Composable
fun QuickComposer(
    state: QuickComposerUi,
    onEvent: (QuickComposerEvent) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    val shadows = TroupeTheme.shadows
    val shape = RoundedCornerShape(26.dp)
    val field = TroupeTheme.typography.field.copy(color = colors.foreground)
    val sendEnabled = state.enabled && state.canSend && !state.sending
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .alpha(if (state.enabled) 1f else 0.6f)
            .troupeShadow(shadows.control, shape, fill = colors.card)
            .padding(start = 4.dp, end = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TroupeIconButton(
            icon = TroupeIcons.Plus,
            contentDescription = "New chat",
            onClick = { onEvent(QuickComposerEvent.Expand) },
            enabled = state.enabled,
            iconSize = 20.dp,
            tint = colors.secondaryForeground,
        )
        BasicTextField(
            value = state.text,
            onValueChange = { onEvent(QuickComposerEvent.TextChanged(it)) },
            enabled = state.enabled,
            singleLine = true,
            textStyle = field,
            cursorBrush = SolidColor(colors.foreground),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.Sentences,
                imeAction = ImeAction.Send,
            ),
            keyboardActions = KeyboardActions(onSend = { if (sendEnabled) onEvent(QuickComposerEvent.Send) }),
            modifier = Modifier
                .weight(1f)
                .padding(horizontal = 4.dp)
                .semantics { contentDescription = "Start a task" },
            decorationBox = { inner ->
                Box(contentAlignment = Alignment.CenterStart) {
                    if (state.text.isEmpty()) {
                        Text(
                            text = state.placeholder,
                            style = field,
                            color = colors.mutedForeground,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    inner()
                }
            },
        )
        AgentChip(state = state, onClick = { onEvent(QuickComposerEvent.Expand) })
        SendButton(
            enabled = sendEnabled,
            ready = state.canSend,
            sending = state.sending,
            onClick = { onEvent(QuickComposerEvent.Send) },
        )
    }
}

/** `.agb`: the agent's logo and a chevron in a hairline pill, inside a 44dp target. */
@Composable
private fun AgentChip(state: QuickComposerUi, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val pill = RoundedCornerShape(17.dp)
    Box(
        Modifier
            .heightIn(min = TroupeTouch.Floor)
            .clickable(interactionSource = null, indication = null, enabled = state.enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = "Agent ${state.agentName}, change agent" },
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier
                .heightIn(min = 34.dp)
                .border(TroupeHairline.Thin, colors.popoverEdge, pill)
                .padding(horizontal = 10.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            AgentGlyph(logo = state.agentLogo, name = state.agentName, size = 14.dp)
            Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(14.dp))
        }
    }
}

/** `.sendb`: blue with the emboss once there is a task to send, muted until then. */
@Composable
private fun SendButton(enabled: Boolean, ready: Boolean, sending: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val shadows = TroupeTheme.shadows
    Box(
        Modifier
            .size(TroupeTouch.Floor)
            .clickable(interactionSource = null, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = "Start chat" },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .size(36.dp)
                .troupeShadow(
                    if (ready) shadows.emboss else TroupeShadow.None,
                    TroupeRadii.Full,
                    fill = if (ready) colors.primaryFill else colors.muted,
                ),
            contentAlignment = Alignment.Center,
        ) {
            if (sending) {
                TroupeSpinner(size = 16.dp, tint = if (ready) colors.primaryForeground else colors.mutedForeground)
            } else {
                Icon(
                    TroupeIcons.ArrowUp,
                    contentDescription = null,
                    tint = if (ready) colors.primaryForeground else colors.mutedForeground,
                    modifier = Modifier.size(18.dp),
                )
            }
        }
    }
}
