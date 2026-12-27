package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.words
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.markdown.CodeBlockView
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalProseColor
import dev.usetroupe.android.feature.chat.transcript.markdown.MdCodeBlock

/** Words, notices, tags and pictures of the standard list. */
internal val ReportText: Map<String, CardDrawing> = drawings {
    draw("TextContent") { Content(it) }
    draw("MarkDownRenderer") {
        val said = cited(it.text("textMarkdown"), LocalSources.current)
        Framed(it.text("variant").ifEmpty { "clear" }, 12.dp, Modifier.fillMaxWidth()) { CardMarkdown(said) }
    }
    draw("CodeBlock") { CodeBlockView(MdCodeBlock(it.text("language").ifBlank { null }, it.text("codeString"), closed = true)) }
    draw("Callout", "TextCallout") { if (shown(it)) Notice(it) }
    draw("Label") { CardWords(it.text("text"), TroupeTheme.typography.button) }
    // In a box of its own, so what is around it does not stretch it.
    draw("Tag") { Box { Tag(it) } }
    draw("TagBlock") { Tags(it) }
    draw("Icon") { Icon(iconOf(it), contentDescription = null, tint = cardInk().fore, modifier = Modifier.size(20.dp)) }
    draw("Image", "ImageBlock") { Picture(it.text("src"), it.text("alt")) }
    draw("ImageGallery") { Gallery(it) }
}

/** Text that may hold inline Markdown, with its citations linked. */
@Composable
internal fun Rich(text: String, style: TextStyle = TroupeTheme.typography.body, color: Color = cardInk().fore) {
    val said = cited(text, LocalSources.current)
    if ('\n' in said) {
        CompositionLocalProvider(LocalProseColor provides color) { CardMarkdown(said) }
    } else {
        CardProse(said, style, color)
    }
}

/** [text] with each `[1]` that names one of [sources] made a link to it. */
internal fun cited(text: String, sources: List<Source>): String {
    if (sources.isEmpty()) return text
    return Citation.replace(text) { found ->
        val url = found.groupValues[1].toIntOrNull()?.let { sources.getOrNull(it - 1) }?.url.orEmpty()
        // `[1](…)` is a link already.
        if (!isWeb(url) || text.startsWith("(", found.range.last + 1)) {
            found.value
        } else {
            "[\\[${found.groupValues[1]}\\]](<${url.filterNot { it in "<>\n" }}>)"
        }
    }
}

private val Citation = Regex("""\[(\d+)]""")

@Composable
private fun Content(element: CardElement) {
    val type = TroupeTheme.typography
    when (element.text("size")) {
        "small" -> Rich(element.text("text"), type.caption, cardInk().quiet)
        "small-heavy" -> Rich(element.text("text"), type.button)
        "large" -> Rich(element.text("text"), titleStyle("lg").copy(fontWeight = FontWeight.Normal))
        "large-heavy" -> Rich(element.text("text"), titleStyle("lg"))
        else -> Rich(element.text("text"))
    }
}

/** What a notice stands for: its sign and its colour. */
internal enum class Tone { Info, Warning, Danger, Success }

private fun toneOf(name: String): Tone = when (name) {
    "warning" -> Tone.Warning
    "error", "danger" -> Tone.Danger
    "success" -> Tone.Success
    else -> Tone.Info
}

/** `Callout` and `TextCallout`: a notice in its tone, as the app's own notices. */
@Composable
private fun Notice(element: CardElement) {
    val colors = TroupeTheme.colors
    val (sign: ImageVector, ink: Color) = when (toneOf(element.text("variant"))) {
        Tone.Info -> TroupeIcons.Info to colors.mutedForeground
        Tone.Warning -> TroupeIcons.AlertTriangle to colors.warning
        Tone.Danger -> TroupeIcons.AlertCircle to colors.destructive
        Tone.Success -> TroupeIcons.CircleCheck to colors.success
    }
    val plain = ink == colors.mutedForeground
    val edge = if (plain) colors.border else ink.copy(alpha = 0.2f)
    val wash = if (plain) colors.foreground.copy(alpha = 0.03f) else ink.copy(alpha = 0.1f)
    Row(
        Modifier
            .fillMaxWidth()
            .background(wash, TroupeRadii.LgShape)
            .border(TroupeHairline.Regular, edge, TroupeRadii.LgShape)
            .padding(horizontal = 12.dp, vertical = 10.dp)
            // One bound to a `$name` appears after a press.
            .semantics { if (element["visible"] != null) liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(sign, contentDescription = null, tint = ink, modifier = Modifier.padding(top = 4.dp).size(16.dp))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            if (element.text("title").isNotEmpty()) CardWords(element.text("title"), titleStyle("sm"))
            if (element.text("description").isNotEmpty()) Rich(element.text("description"))
        }
    }
}

/** The icon an `Icon` names, or its category's where the app has none of that name. */
internal fun iconOf(element: CardElement): ImageVector {
    val name = element.text("name")
    return cardIcon(if (hasIcon(name)) name else categoryIcon(element.text("category"))) ?: TroupeIcons.CircleDot
}

private fun categoryIcon(category: String): String = when (iconName(category)) {
    "account", "people" -> "user"
    "arrows" -> "arrow-right"
    "brands", "shopping" -> "package"
    "communication", "social" -> "message-square"
    "connectivity" -> "wifi"
    "design" -> "palette"
    "development" -> "code"
    "devices" -> "smartphone"
    "files" -> "file"
    "home", "buildings" -> "house"
    "layout" -> "layout-grid"
    "mail" -> "at-sign"
    "multimedia" -> "music"
    "navigation", "travel" -> "map-pin"
    "notifications" -> "bell"
    "photography" -> "camera"
    "security" -> "shield"
    "text" -> "type"
    "time" -> "clock"
    "tools" -> "wrench"
    else -> "circle-dot"
}

@Composable
private fun Tag(element: CardElement) {
    val icon = element.inner("icon")
    val name = icon?.text("name").orEmpty()
    Badge(
        text = element.text("text"),
        color = element.text("variant"),
        icon = if (icon == null) "" else name.takeIf(::hasIcon) ?: categoryIcon(icon.text("category")),
    )
}

@Composable
private fun Tags(element: CardElement) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        opened(element.items("tags")).forEach { tag ->
            when {
                tag is CardElement -> if (tag.name == "Tag") Tag(tag)
                tag.words().isNotEmpty() -> Badge(tag.words(), color = "", icon = "")
            }
        }
    }
}

@Composable
private fun Gallery(element: CardElement) {
    val images = element.fields("images")
    if (images.isEmpty()) return
    CardCells(images.size, columns = 3, least = 140.dp, gap = 8.dp, knowSizes = true, modifier = Modifier.fillMaxWidth()) { n ->
        val image = images[n]
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Picture(image.text("src"), image.text("alt"), ratio = 4f / 3f, radius = 10.dp, whole = false)
            if (image.text("details").isNotEmpty()) CardWords(image.text("details"), TroupeTheme.typography.caption, cardInk().quiet)
        }
    }
}

/**
 * The picture at [src], cropped to [ratio] or in its own shape. [whole] shows all of it.
 */
@Composable
internal fun Picture(src: String, alt: String, ratio: Float? = null, radius: Dp = 12.dp, whole: Boolean = true) {
    TODO()
}
