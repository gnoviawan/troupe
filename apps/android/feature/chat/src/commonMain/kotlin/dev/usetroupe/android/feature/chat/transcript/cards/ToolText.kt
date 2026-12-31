package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.words
import dev.usetroupe.android.core.design.INTER_NUMERIC_FEATURES
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.markdown.CodeBlockView
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalMarkdownActions
import dev.usetroupe.android.feature.chat.transcript.markdown.MdCodeBlock

/** Words of the tool list. */
internal val ToolText: Map<String, CardDrawing> = drawings {
    draw("Title") {
        CardWords(it.text("text"), titleStyle(it.text("size")), wordsInk(it.text("color")), Modifier.semantics { heading() })
    }
    draw("Text") { Paragraph(it) }
    draw("Caption") { CardWords(it.text("text"), TroupeTheme.typography.caption, wordsInk(it.text("color"), cardInk().quiet)) }
    draw("Label") { CardWords(it.text("text"), TroupeTheme.typography.button) }
    draw("Badge") { Badge(it.text("text"), it.text("color"), it.text("icon")) }
    draw("Icon") { Glyph(it) }
    draw("Link") { TextLink(it) }
    draw("Markdown") { CardMarkdown(it.text("text"), Modifier.fillMaxWidth()) }
    draw("Quote") { Quote(it) }
    draw("Code") { CodeBlockView(MdCodeBlock(it.text("language").ifBlank { null }, it.text("code"), closed = true)) }
}

/** The size a title names. The largest are often numbers that change under a slider, so their figures are of one width. */
@Composable
internal fun titleStyle(size: String): TextStyle {
    val (font, line) = when (size) {
        "sm" -> 15 to 24
        "lg" -> 18 to 26
        "xl" -> 20 to 28
        "2xl" -> 24 to 32
        "3xl" -> 30 to 38
        else -> 17 to 24
    }
    val base = TroupeTheme.typography.body
    return base.copy(
        fontSize = font.sp,
        lineHeight = line.sp,
        fontWeight = FontWeight.SemiBold,
        fontFeatureSettings = if (font >= 20) INTER_NUMERIC_FEATURES else base.fontFeatureSettings,
    )
}

/** `Text`: words of one look, or a line of words and components. */
@Composable
private fun CardScope.Paragraph(element: CardElement) {
    val struck = element.on("lineThrough")
    val base = if (element.text("size") == "lg") TroupeTheme.typography.field else TroupeTheme.typography.body
    val style = base.copy(
        lineHeight = if (element.text("size") == "xs") 20.sp else base.lineHeight,
        fontWeight = when (element.text("weight")) {
            "medium" -> FontWeight.Medium
            "semibold" -> FontWeight.SemiBold
            else -> base.fontWeight
        },
        fontStyle = if (element.on("italic")) FontStyle.Italic else base.fontStyle,
        textDecoration = if (struck) TextDecoration.LineThrough else null,
        fontFeatureSettings = if (element.on("tabularNums")) INTER_NUMERIC_FEATURES else base.fontFeatureSettings,
    )
    val ink = wordsInk(element.text("color"), if (struck) cardInk().quiet else cardInk().fore)
    val parts = element["text"]
    val most = element.number("maxLines")?.takeIf { it >= 1 }?.coerceAtMost(100.0)?.toInt()
    when {
        parts is CardValue.Items -> FlowRow(
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            parts.items.forEachIndexed { n, part ->
                key(n) {
                    Box(Modifier.align(Alignment.CenterVertically)) {
                        if (part is CardElement) Draw(part, n) else CardProse(part.words(), style, ink)
                    }
                }
            }
        }
        struck || most != null -> CardWords(element.text("text"), style, ink, maxLines = most ?: Int.MAX_VALUE)
        else -> CardProse(element.text("text"), style, ink)
    }
}

/** A short label with its colour's dot, or an icon, before it. A long one wraps, so its ends are not round. */
@Composable
internal fun Badge(text: String, color: String, icon: String) {
    val colors = TroupeTheme.colors
    val tint = if (color.isEmpty() || color == "neutral") null else cardColor(colors, color)
    val glyph = cardIcon(icon)
    Row(
        Modifier.background(colors.muted, RoundedCornerShape(10.dp)).padding(horizontal = 8.dp, vertical = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (glyph != null) {
            Icon(glyph, contentDescription = null, tint = tint ?: colors.mutedForeground, modifier = Modifier.size(14.dp))
        } else if (tint != null) {
            Box(Modifier.size(6.dp).background(tint, TroupeRadii.Full))
        }
        CardWords(text, TroupeTheme.typography.sheetRowTitle, colors.foreground)
    }
}

@Composable
private fun Glyph(element: CardElement) {
    val icon = cardIcon(element.text("name")) ?: return
    val size = when (element.text("size")) {
        "sm" -> 16.dp
        "lg" -> 24.dp
        "xl" -> 32.dp
        else -> 20.dp
    }
    val tint = cardColor(TroupeTheme.colors, element.text("color")) ?: cardInk().fore
    Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(size))
}

internal fun isWeb(url: String): Boolean = url.startsWith("https://", ignoreCase = true) || url.startsWith("http://", ignoreCase = true)

@Composable
private fun TextLink(element: CardElement) {
    val url = element.text("url").trim()
    val label = element.text("text")
    if (!isWeb(url)) {
        CardWords(label)
        return
    }
    val actions = LocalMarkdownActions.current
    val ink = TroupeTheme.colors.primary.readableOn(cardInk().ground)
    Row(
        Modifier.clickable(interactionSource = null, indication = null, role = Role.Button, onClickLabel = "Open link") { actions.onExternalLink(url) },
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CardWords(label.ifEmpty { url.substringAfter("://").substringBefore('/') }, TroupeTheme.typography.button, ink, Modifier.weight(1f, fill = false))
        Icon(TroupeIcons.ExternalLink, contentDescription = null, tint = ink, modifier = Modifier.size(14.dp))
    }
}

/** `Quote`, as a reply's own quotes draw. */
@Composable
private fun Quote(element: CardElement) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        CardMarkdown(element.text("text").lines().joinToString("\n") { "> $it" }, Modifier.fillMaxWidth())
        val cite = element.text("cite")
        if (cite.isNotEmpty()) CardWords(cite, TroupeTheme.typography.caption, cardInk().quiet, Modifier.padding(start = 14.dp))
    }
}
