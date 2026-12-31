package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.key
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.VectorPainter
import androidx.compose.ui.graphics.vector.rememberVectorPainter
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.data.composer.PromptToken
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeIcons

/** Where a pill's glyph goes: the no-break space at [offset] is widened to hold it. */
@Immutable
internal data class TokenGlyph(val offset: Int, val icon: ImageVector, val tint: Color)

/** Prompt text with its pills styled, and the glyphs [tokenGlyphs] draws in front of them. */
@Immutable
internal data class TokenText(val text: AnnotatedString, val glyphs: List<TokenGlyph>)

/**
 * [text] with each pill drawn as the PWA's chip: a 12px glyph, then the label in medium weight and
 * the chip's colour, with no fill (`SkillChip.tsx`, `CommandChip.tsx`, `FileChip.tsx`,
 * `ToolChip.tsx`). One no-break space goes in before each label, so the glyph keeps its place when
 * the line wraps.
 */
internal fun tokenText(text: String, tokens: List<DraftToken>, colors: TroupeColors): TokenText {
    val glyphs = ArrayList<TokenGlyph>(tokens.size)
    val styled = buildAnnotatedString {
        var last = 0
        for (t in tokens) {
            append(text.substring(last, t.start))
            val look = lookOf(t.token, colors)
            glyphs += TokenGlyph(length, look.icon, look.tint)
            withStyle(SpanStyle(letterSpacing = GLYPH_ROOM)) { append(NO_BREAK_SPACE) }
            val muted = (t.token as? PromptToken.Context)?.preview?.length ?: 0
            withStyle(SpanStyle(color = look.label, fontWeight = FontWeight.Medium)) { append(text.substring(t.start, t.end - muted)) }
            if (muted > 0) withStyle(SpanStyle(color = colors.mutedForeground)) { append(text.substring(t.end - muted, t.end)) }
            last = t.end
        }
        append(text.substring(last))
    }
    return TokenText(styled, glyphs)
}

private class TokenLook(val icon: ImageVector, val tint: Color, val label: Color = tint)

private fun lookOf(token: PromptToken, colors: TroupeColors): TokenLook = when (token) {
    is PromptToken.Skill -> TokenLook(TroupeIcons.Sparkles, colors.primary)
    is PromptToken.Command -> TokenLook(TroupeIcons.TerminalSquare, colors.mutedForeground)
    is PromptToken.File -> TokenLook(if (token.isFolder) TroupeIcons.Folder else TroupeIcons.File, colors.mutedForeground)
    is PromptToken.Context -> TokenLook(TroupeIcons.BlockQuote, colors.mutedForeground, colors.foreground)
    is PromptToken.Conversation -> TokenLook(TroupeIcons.MessageSquare, colors.primary)
    is PromptToken.Canvas -> TokenLook(TroupeIcons.Layers, colors.primary)
    is PromptToken.Note -> TokenLook(TroupeIcons.Note, colors.mutedForeground, colors.foreground)
    is PromptToken.Tool -> TokenLook(
        when (token.id) {
            "browser" -> TroupeIcons.Globe
            "canvas" -> TroupeIcons.Canvas
            "comu" -> TroupeIcons.Monitor
            "automations" -> TroupeIcons.CalendarClock
            else -> TroupeIcons.Bot
        },
        colors.mutedForeground,
        colors.foreground,
    )
}

/** Draws the glyphs of [tokens] where [layout] put their no-break spaces. */
@Composable
internal fun Modifier.tokenGlyphs(tokens: TokenText, layout: () -> TextLayoutResult?): Modifier {
    if (tokens.glyphs.isEmpty()) return this
    val painters = HashMap<ImageVector, VectorPainter>()
    for (icon in tokens.glyphs.map { it.icon }.distinct()) key(icon) { painters[icon] = rememberVectorPainter(icon) }
    return drawBehind {
        // The layout can still be the previous text's for one frame; its offsets are not ours.
        val laidOut = layout()?.takeIf { it.layoutInput.text.text == tokens.text.text } ?: return@drawBehind
        val side = GLYPH.toPx()
        // The glyph's middle sits on the middle of the capitals, about 0.36em over the baseline.
        val rise = laidOut.layoutInput.style.fontSize.toPx() * CAP_MIDDLE + side / 2
        for (glyph in tokens.glyphs) {
            val left = laidOut.getBoundingBox(glyph.offset).left
            val top = laidOut.getLineBaseline(laidOut.getLineForOffset(glyph.offset)) - rise
            translate(left, top) {
                with(painters.getValue(glyph.icon)) { draw(Size(side, side), colorFilter = ColorFilter.tint(glyph.tint)) }
            }
        }
    }
}

/**
 * The draft field's transform: the styled pills of [tokens], with the glyph's no-break space mapped
 * onto the pill's start, so the caret and the keyboard keep the draft's own offsets.
 */
internal fun tokenTransform(styled: TokenText): TransformedText = TransformedText(
    styled.text,
    object : OffsetMapping {
        // The nth glyph sits n characters further right than the pill it belongs to.
        override fun originalToTransformed(offset: Int): Int =
            offset + styled.glyphs.withIndex().count { (n, glyph) -> glyph.offset - n < offset }

        override fun transformedToOriginal(offset: Int): Int = offset - styled.glyphs.count { it.offset < offset }
    },
)

private const val NO_BREAK_SPACE = "\u00A0"

/** The chips' 12px glyph, in sp so it grows with the text. */
private val GLYPH = 12.sp

/** With the no-break space's own width, room for the glyph and the chips' 4px gap. */
private val GLYPH_ROOM = 12.sp
private const val CAP_MIDDLE = 0.36f
