package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow
import kotlinx.coroutines.launch

/** Distance from the bottom within which the reader counts as pinned (`BOTTOM_THRESHOLD_PX`). */
private val THOUGHT_PIN_THRESHOLD = 48.dp

/**
 * A stretch of thinking: "Thinking… · 12 lines" shimmering while it streams at the live tail (open
 * until the reader taps), "Thought · 12 lines" after (auto-closed). The text box caps at 200dp and
 * follows its live edge while the reader stays near the bottom; More lifts the cap
 * (`ThoughtGroup.tsx`).
 */
@Composable
fun ThoughtGroup(
    messages: List<WorkMessage>,
    isLiveTail: Boolean,
    modifier: Modifier = Modifier,
    initiallyOpen: Boolean = false,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val streaming = isLiveTail && messages.any { it.streaming }
    val text = thoughtText(messages)
    val lines = thoughtLineCount(text)
    val groupKey = messages.firstOrNull()?.id ?: ""
    var open by rememberSaveable(groupKey) { mutableStateOf(initiallyOpen || streaming) }
    var userOverride by rememberSaveable(groupKey) { mutableStateOf(initiallyOpen) }
    var expanded by rememberSaveable(groupKey) { mutableStateOf(false) }
    LaunchedEffect(streaming) { if (!userOverride) open = streaming }
    LaunchedEffect(open) { if (!open) expanded = false }

    Column(modifier.fillMaxWidth().padding(top = 8.dp)) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = ChatRowMinHeight)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                ) {
                    userOverride = true
                    open = !open
                }
                .semantics { stateDescription = if (open) "Expanded" else "Collapsed" },
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                Modifier.weight(1f),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(TroupeIcons.Brain, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    ThinkingLabel(
                        text = if (streaming) "Thinking…" else "Thought",
                        shimmer = streaming,
                        style = type.row.copy(fontWeight = FontWeight.Medium),
                    )
                    if (lines > 0) {
                        Text(
                            text = " · $lines line${if (lines == 1) "" else "s"}",
                            style = type.numeric,
                            color = colors.mutedForeground,
                            maxLines = 1,
                        )
                    }
                }
            }
            DisclosureChevron(open, tint = colors.mutedForeground)
        }
        ChatCollapse(open) {
            ThoughtBody(text, streaming, expanded, onToggleExpanded = { expanded = !expanded })
        }
    }
}

@Composable
private fun ThoughtBody(text: String, streaming: Boolean, expanded: Boolean, onToggleExpanded: () -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val scroll = rememberScrollState()
    val scope = rememberCoroutineScope()
    val reduced = TroupeTheme.reducedMotion
    val threshold = with(LocalDensity.current) { THOUGHT_PIN_THRESHOLD.toPx() }
    val distance = scroll.maxValue - scroll.value
    val pinned = distance <= threshold
    val overflows = scroll.maxValue > 1
    val showJump = streaming && !expanded && !pinned && scroll.maxValue > threshold
    // Live-edge follow: while streaming and collapsed, stick to the bottom when the reader is near it.
    LaunchedEffect(scroll.maxValue, streaming, expanded) {
        if (streaming && !expanded && pinned) scroll.scrollTo(scroll.maxValue)
    }

    Column(Modifier.fillMaxWidth().padding(top = 6.dp, bottom = 8.dp, start = 12.dp)) {
        Box(Modifier.fillMaxWidth()) {
            Box(
                Modifier
                    .fillMaxWidth()
                    .then(if (expanded) Modifier else Modifier.heightIn(max = 200.dp).verticalScroll(scroll)),
            ) {
                Text(text = thoughtAnnotated(text), style = type.row, color = colors.mutedForeground)
            }
            if (showJump) {
                Box(
                    modifier = Modifier
                        .align(Alignment.BottomEnd)
                        .padding(6.dp)
                        .size(ChatRowMinHeight)
                        .troupeShadow(TroupeTheme.shadows.md, TroupeRadii.Full, fill = colors.background)
                        .border(1.dp, colors.border, TroupeRadii.Full)
                        .clickable(role = Role.Button) {
                            scope.launch {
                                if (reduced) scroll.scrollTo(scroll.maxValue) else scroll.animateScrollTo(scroll.maxValue)
                            }
                        }
                        .semantics { contentDescription = "Jump to latest thinking" },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(TroupeIcons.ArrowDown, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(13.dp))
                }
            }
        }
        if (expanded || overflows) {
            Row(
                modifier = Modifier
                    .padding(top = 4.dp)
                    .heightIn(min = ChatRowMinHeight)
                    .clickable(role = Role.Button, onClick = onToggleExpanded)
                    .semantics { contentDescription = if (expanded) "Collapse thinking" else "Expand all thinking" }
                    .padding(horizontal = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(
                    if (expanded) TroupeIcons.Minimize2 else TroupeIcons.Maximize2,
                    contentDescription = null,
                    tint = colors.mutedForeground,
                    modifier = Modifier.size(12.dp),
                )
                Text(if (expanded) "Less" else "More", style = type.row, color = colors.mutedForeground)
            }
        }
    }
}
