package dev.usetroupe.android.feature.projects.shell

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.LocalRowEnd
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.answer
import dev.usetroupe.android.core.design.raised
import kotlinx.coroutines.delay

/**
 * A chat of Home's list. The one to answer next is the page's one card: its row, then what it asks and
 * the buttons. It is the same row with and without the card, so a chat that becomes the card, or stops
 * being it, keeps its words in place while the rest fades around them.
 */
@Composable
internal fun HomeChatItem(
    chat: HomeChatUi,
    onOpen: () -> Unit,
    onLongClick: () -> Unit,
    onAnswer: (requestId: String, allow: Boolean) -> Unit,
    modifier: Modifier = Modifier,
    onArchive: (() -> Unit)? = null,
) {
    val card = chat.card
    val raised = card != null
    val motion = TroupeTheme.motion
    val lift = animateFloatAsState(if (raised) 1f else 0f, motion.part(appearing = false), label = "card")
    val fading by remember { derivedStateOf { lift.value > 0f } }
    val inset by animateDpAsState(if (raised) CardInset else 0.dp, motion.travel(), label = "card-inset")
    // What fades out is what the card held last.
    val held = remember { arrayOfNulls<AskCardUi>(1) }
    if (card != null) held[0] = card
    val shown = card ?: held[0].takeIf { fading }

    Box(modifier.fillMaxWidth()) {
        if (shown != null) {
            Box(Modifier.matchParentSize().graphicsLayer { alpha = lift.value }) {
                Box(Modifier.matchParentSize().padding(start = 8.dp, top = 2.dp, end = 8.dp, bottom = 6.dp).raised())
            }
        }
        Column(
            if (raised) Modifier.padding(start = 8.dp, top = 2.dp, end = 8.dp, bottom = 6.dp).clip(TroupeRadii.CardShape).padding(top = 4.dp) else Modifier,
        ) {
            CompositionLocalProvider(
                LocalTextEdge provides if (raised) TroupeLayout.RaisedInset else TroupeLayout.TextEdge,
                LocalRowEnd provides if (raised) TroupeLayout.RaisedEnd else TroupeLayout.RowEnd,
            ) {
                ChatRow(
                    chat.row,
                    onClick = onOpen,
                    onLongClick = onLongClick,
                    modifier = Modifier.offset { IntOffset(0, (inset - if (raised) CardInset else 0.dp).roundToPx()) },
                    raised = raised,
                    // The card holds a decision; its menu has Archive.
                    onArchive = onArchive.takeIf { !raised && !chat.answered },
                )
            }
            if (shown != null) {
                CardBody(shown, raised, onOpen, onAnswer, Modifier.graphicsLayer { alpha = lift.value }.then(if (raised) Modifier else NoHeight))
            }
        }
    }
}

/** How much lower the first line stands in the card. */
private val CardInset = 6.dp
internal val ButtonsOut = 6.dp

/** The buttons come after the card they stand on. */
private const val BUTTONS_AFTER_MS = 80

/** It fades out over what moves up. */
private val NoHeight = Modifier.layout { measurable, constraints ->
    val body = measurable.measure(constraints)
    layout(body.width, 0) { body.placeRelative(0, 0) }
}

@Composable
private fun CardBody(card: AskCardUi, raised: Boolean, onOpen: () -> Unit, onAnswer: (String, Boolean) -> Unit, modifier: Modifier) {
    val motion = TroupeTheme.motion
    val buttons = animateFloatAsState(
        if (raised) 1f else 0f,
        if (raised && !motion.reduced) tween(TroupeDurations.PART_IN, BUTTONS_AFTER_MS, TroupeEasing.Out) else motion.part(appearing = false),
        label = "card-buttons",
    )
    // The words stay on the page's text edge when the card's margin is gone. The buttons start 6dp before them.
    val edge = if (raised) TroupeLayout.RaisedInset else TroupeLayout.TextEdge
    Column(modifier.padding(start = edge - ButtonsOut, end = TroupeLayout.RaisedEnd, bottom = 12.dp)) {
        AskWords(card, Modifier.padding(start = ButtonsOut), commandLines = 2, textLines = 3)
        CardEnd(card, onOpen, onAnswer, Modifier.padding(top = 12.dp).graphicsLayer { alpha = buttons.value })
    }
}

/** What [card] asks. A command it offers to allow is there in full. */
@Composable
internal fun AskWords(card: AskCardUi, modifier: Modifier, commandLines: Int, textLines: Int) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(modifier) {
        if (card.coming) {
            Box(Modifier.fillMaxWidth(0.6f).height(with(LocalDensity.current) { type.command.lineHeight.toDp() }), contentAlignment = Alignment.CenterStart) {
                Box(Modifier.fillMaxWidth().height(12.dp).background(colors.muted, RoundedCornerShape(6.dp)))
            }
        }
        card.command?.let { command ->
            val whole = card.button is CardButton.Allow
            Text(command, style = type.command, color = colors.foreground, maxLines = if (whole) Int.MAX_VALUE else commandLines, overflow = TextOverflow.Ellipsis)
        }
        card.text?.let { Text(it, style = type.body, color = colors.foreground, maxLines = textLines, overflow = TextOverflow.Ellipsis) }
        card.problem?.let {
            Text(
                it,
                style = type.listSecond,
                color = colors.destructive,
                modifier = Modifier.padding(top = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
    }
}

/**
 * The buttons of [card], or what was just chosen in their place. They reach [ButtonsOut] past the words.
 *
 * @param primary the first one is the page's blue button
 * @param equal see [ButtonRow]
 * @param place where the card stands. When it changes, a tap may still be for the card that stood here before
 */
@Composable
internal fun CardEnd(card: AskCardUi, onOpen: () -> Unit, onAnswer: (String, Boolean) -> Unit, modifier: Modifier, primary: Boolean = true, equal: Boolean = false, place: Any? = null) {
    val motion = TroupeTheme.motion
    AnimatedContent(
        targetState = card.said,
        transitionSpec = { motion.partIn togetherWith motion.partOut },
        contentKey = { it != null },
        modifier = modifier,
        label = "card-end",
    ) { said ->
        if (said != null) SaidLine(said, Modifier.padding(start = ButtonsOut)) else CardButtons(card, onOpen, onAnswer, primary, equal, place)
    }
}

@Composable
private fun SaidLine(said: Said, modifier: Modifier) {
    val colors = TroupeTheme.colors
    Row(
        modifier.fillMaxWidth().heightIn(min = 44.dp).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        when (said.icon) {
            Said.Icon.Waiting -> TroupeSpinner(size = 16.dp)
            Said.Icon.Allowed -> Icon(TroupeIcons.Check, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(18.dp))
            Said.Icon.Rejected -> Icon(TroupeIcons.X, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(18.dp))
        }
        Text(said.words, style = TroupeTheme.typography.listTitle.copy(fontWeight = FontWeight.Medium), color = colors.secondaryForeground)
    }
}

@Composable
private fun CardButtons(card: AskCardUi, onOpen: () -> Unit, onAnswer: (String, Boolean) -> Unit, primary: Boolean, equal: Boolean, place: Any?) {
    val haptics = LocalHapticFeedback.current
    // The list moves under the thumb when the next chat becomes the card, so its buttons wait a moment.
    var ready by remember(card.requestId, place) { mutableStateOf(false) }
    LaunchedEffect(card.requestId, place) {
        delay(TAP_GUARD_MS)
        ready = true
    }
    fun answer(allow: Boolean) {
        if (!ready) return
        haptics.answer()
        onAnswer(card.requestId, allow)
    }
    ButtonRow(equal = equal) {
        val button = card.button
        TroupeButton(
            text = button.label,
            onClick = { if (button is CardButton.Allow) answer(allow = true) else if (ready) onOpen() },
            variant = if (primary) TroupeButtonVariant.Primary else TroupeButtonVariant.Secondary,
            size = TroupeButtonSize.Phone,
        )
        if (card.canReject) {
            TroupeButton(text = "Reject", onClick = { answer(allow = false) }, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone)
        }
    }
}

private const val TAP_GUARD_MS = 400L
