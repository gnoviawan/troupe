package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardRun
import dev.usetroupe.android.core.cards.CardStep
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import kotlinx.coroutines.delay

/** What the reader presses in the tool list. */
internal val ToolButtons: Map<String, CardDrawing> = drawings {
    draw("Button") { PlainButton(it) }
    draw("IconButton") { RoundButton(it) }
    draw("Pressable") { Pressable(it) }
}

/** Whether a press of this sends the reader's words to the agent. A button without steps does. */
internal val CardRun.sends: Boolean get() = plan?.steps?.any { it is CardStep.ToAssistant } ?: true

private val CardRun.copies: Boolean get() = plan?.steps.orEmpty().any { it is CardStep.Custom && it.name == "CopyToClipboard" }

/** Presses [run], and is true for a moment after it copied something. */
@Composable
private fun CardScope.rememberCopied(run: CardRun?): Pair<Boolean, () -> Unit> {
    var copied by remember { mutableStateOf(false) }
    LaunchedEffect(copied) {
        if (copied) {
            delay(COPIED_MS)
            copied = false
        }
    }
    return copied to {
        if (run != null) {
            press(run)
            if (run.copies) copied = true
        }
    }
}

private const val COPIED_MS = 1500L

@Composable
private fun CardScope.PlainButton(element: CardElement) {
    val label = element.text("label")
    val run = page.run(element, label, plainSends = true)
    val colors = TroupeTheme.colors
    val solid = element.asksToFill()
    val filled = solid && face.fills
    val color = element.text("color")
    val variant = when {
        filled && color == "danger" -> TroupeButtonVariant.Destructive
        filled -> TroupeButtonVariant.Primary
        element.text("variant") == "ghost" -> TroupeButtonVariant.Ghost
        else -> TroupeButtonVariant.Secondary
    }
    val ink = when {
        filled -> null
        color == "danger" -> colors.destructive
        color == "success" -> colors.success
        else -> null
    }
    if (form != null && solid && run?.sends == true) {
        SideEffect { if (form.sending[place] != run) form.sending[place] = run }
        DisposableEffect(form, place) { onDispose { form.sending.remove(place) } }
    }
    val (copied, onPress) = rememberCopied(run)
    TroupeButton(
        onClick = onPress,
        modifier = if (element.on("block")) Modifier.fillMaxWidth() else Modifier,
        variant = variant,
        enabled = run != null,
    ) {
        CompositionLocalProvider(LocalContentColor provides (ink ?: LocalContentColor.current)) {
            val icon = if (copied) TroupeIcons.Check else cardIcon(element.text("icon"))
            if (icon != null) Icon(icon, contentDescription = if (copied) "Copied" else null, modifier = Modifier.size(16.dp))
            // A long label wraps: a program cannot know how wide the phone is.
            Text(
                label,
                style = TroupeTheme.typography.button,
                textAlign = TextAlign.Center,
                modifier = Modifier.weight(1f, fill = false).padding(vertical = 6.dp),
            )
        }
    }
}

@Composable
private fun CardScope.RoundButton(element: CardElement) {
    val name = element.text("icon")
    val icon = cardIcon(name) ?: return
    val label = element.text("label").ifEmpty { iconName(name).replace('-', ' ') }
    val run = page.run(element, label, plainSends = false)
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val solid = element.text("variant") == "solid" && face.fills
    val (copied, onPress) = rememberCopied(run)
    val fill = when {
        solid && run != null -> if (pressed) colors.primaryFillActive else colors.primaryFill
        solid -> colors.muted
        pressed -> colors.foreground.copy(alpha = 0.10f)
        else -> Color.Transparent
    }
    Box(
        Modifier
            .size(48.dp)
            .alpha(if (run == null && !solid) 0.5f else 1f)
            .background(fill, TroupeRadii.Full)
            .then(if (solid || element.text("variant") == "ghost") Modifier else Modifier.border(TroupeHairline.Regular, colors.border, TroupeRadii.Full))
            .clickable(interaction, indication = null, enabled = run != null, role = Role.Button, onClick = onPress)
            .semantics { contentDescription = if (copied) "Copied" else label },
        contentAlignment = Alignment.Center,
    ) {
        val tint = if (!solid) cardInk().fore else if (run == null) colors.disabledForeground else colors.primaryForeground
        Icon(if (copied) TroupeIcons.Check else icon, contentDescription = null, tint = tint, modifier = Modifier.size(18.dp))
    }
}

/** Any content, made one button. A control inside it keeps its own presses. */
@Composable
private fun CardScope.Pressable(element: CardElement) {
    val colors = TroupeTheme.colors
    val run = page.run(element, spoken(element), plainSends = false)
    val picked = (page.value(element, "selected") as? CardValue.Bool)?.value
    val shape = RoundedCornerShape(element.radius() ?: 8.dp)
    val fill = cardFill(colors, element.text("background"))
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    WithCardInk(if (fill == null) cardInk() else cardInk().on(fill)) {
        val ink = cardInk()
        Box(
            Modifier
                .heightIn(min = 48.dp)
                .clip(shape)
                .then(if (fill != null) Modifier.background(fill) else Modifier)
                .background(if (pressed) ink.fore.copy(alpha = 0.05f) else Color.Transparent)
                .then(
                    when (picked) {
                        true -> Modifier.border(TroupeHairline.Regular, ink.fore.copy(alpha = 0.12f), shape).semantics { selected = true }
                        false -> Modifier.border(TroupeHairline.Regular, colors.border, shape).semantics { selected = false }
                        null -> Modifier
                    },
                )
                .then(if (run != null) Modifier.clickable(interaction, indication = null, role = Role.Button) { press(run) } else Modifier),
            propagateMinConstraints = true,
        ) {
            Lines(element, 4.dp, Modifier.padding(element.space("padding") ?: 10.dp))
            if (picked == true) {
                Box(contentAlignment = Alignment.TopEnd) {
                    Box(
                        Modifier.padding(6.dp).size(16.dp).background(colors.foreground, TroupeRadii.Full),
                        contentAlignment = Alignment.Center,
                    ) { Icon(TroupeIcons.Check, contentDescription = null, tint = colors.background, modifier = Modifier.size(10.dp)) }
                }
            }
        }
    }
}

private val Said = listOf("text", "label", "title", "description", "children")

/** The words in [element] and everything under it, as one line. */
internal fun spoken(element: CardElement): String {
    val out = StringBuilder()
    fun walk(value: CardValue?) {
        when (value) {
            is CardValue.Text -> out.append(if (out.isEmpty()) "" else " ").append(value.value)
            is CardValue.Items -> value.items.forEach(::walk)
            is CardElement -> Said.forEach { walk(value[it]) }
            else -> Unit
        }
    }
    walk(element["children"])
    return out.take(120).toString()
}
