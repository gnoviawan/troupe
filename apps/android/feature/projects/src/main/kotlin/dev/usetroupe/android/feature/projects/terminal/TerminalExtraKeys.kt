package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.keycap

private val KeyShape = RoundedCornerShape(9.dp)

/** What a key shows: a word, a mono symbol or an icon. */
private sealed interface KeyFace {
    data class Word(val text: String) : KeyFace

    data class Symbol(val text: String) : KeyFace

    data class Glyph(val icon: ImageVector) : KeyFace
}

private val ExtraKey.face: KeyFace
    get() = when (this) {
        ExtraKey.Escape -> KeyFace.Word("Esc")
        ExtraKey.Tab -> KeyFace.Word("Tab")
        ExtraKey.Ctrl -> KeyFace.Word("Ctrl")
        ExtraKey.Alt -> KeyFace.Word("Alt")
        ExtraKey.Pipe -> KeyFace.Symbol("|")
        ExtraKey.Tilde -> KeyFace.Symbol("~")
        ExtraKey.Slash -> KeyFace.Symbol("/")
        ExtraKey.Dash -> KeyFace.Symbol("-")
        ExtraKey.Paste -> KeyFace.Glyph(TroupeIcons.ClipboardPaste)
        ExtraKey.Left -> KeyFace.Glyph(TroupeIcons.ArrowLeft)
        ExtraKey.Up -> KeyFace.Glyph(TroupeIcons.ArrowUp)
        ExtraKey.Down -> KeyFace.Glyph(TroupeIcons.ArrowDown)
        ExtraKey.Right -> KeyFace.Glyph(TroupeIcons.ArrowRight)
    }

/**
 * `.e-keys`: two rows of neutral keycaps above the keyboard, every key visible at once. Ctrl and
 * Alt fill with the text colour while armed. A tap never takes focus, so the keyboard stays up.
 */
@Composable
internal fun TerminalExtraKeys(armed: StickyModifiers, onKey: (ExtraKey) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Column(
        modifier
            .fillMaxWidth()
            .background(colors.secondary)
            .hairlineTop(colors.border)
            .padding(horizontal = 3.5.dp, vertical = 4.dp),
    ) {
        listOf(ExtraKey.TopRow, ExtraKey.BottomRow).forEach { row ->
            Row(Modifier.fillMaxWidth()) {
                row.forEach { key ->
                    val on = (key == ExtraKey.Ctrl && armed.ctrl) || (key == ExtraKey.Alt && armed.alt)
                    KeyCap(
                        key = key,
                        armed = on,
                        onClick = { onKey(key) },
                        modifier = Modifier.weight(if (key == ExtraKey.Paste) 1.5f else 1f),
                    )
                }
            }
        }
    }
}

@Composable
private fun KeyCap(key: ExtraKey, armed: Boolean, onClick: () -> Unit, modifier: Modifier) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val sticky = key == ExtraKey.Ctrl || key == ExtraKey.Alt
    val ink = if (armed) colors.background else colors.secondaryForeground
    Box(
        modifier
            .height(48.dp)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .semantics {
                contentDescription = key.label
                if (sticky) selected = armed
            }
            .padding(horizontal = 2.5.dp, vertical = 2.dp),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .fillMaxSize()
                .then(if (armed) Modifier.background(colors.foreground, KeyShape) else Modifier.keycap(KeyShape))
                .border(TroupeHairline.Thin, colors.popoverEdge, KeyShape)
                .background(if (pressed) colors.foreground.copy(alpha = 0.10f) else Color.Transparent, KeyShape),
            contentAlignment = Alignment.Center,
        ) {
            when (val face = key.face) {
                is KeyFace.Word -> Text(face.text, style = TerminalText.keyLabel, color = ink, maxLines = 1)
                is KeyFace.Symbol -> Text(face.text, style = TerminalText.keyMono, color = ink, maxLines = 1)
                is KeyFace.Glyph -> Icon(face.icon, contentDescription = null, tint = ink, modifier = Modifier.size(18.dp))
            }
            if (armed) {
                Box(
                    Modifier
                        .align(Alignment.BottomCenter)
                        .padding(bottom = 5.dp)
                        .size(width = 14.dp, height = 2.dp)
                        .background(colors.background.copy(alpha = 0.7f), RoundedCornerShape(2.dp)),
                )
            }
        }
    }
}
