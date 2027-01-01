package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardEdit
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.words
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalMarkdownActions
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaLoader
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaPlace
import dev.usetroupe.android.feature.chat.transcript.media.MediaFailure
import dev.usetroupe.android.feature.chat.transcript.media.MediaImageState
import dev.usetroupe.android.feature.chat.transcript.media.PlayDisc
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaItem
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaKind
import dev.usetroupe.android.feature.chat.transcript.media.TILE_IMAGE_PX
import dev.usetroupe.android.feature.chat.transcript.media.mediaAddress
import dev.usetroupe.android.feature.chat.transcript.media.mediaFailureText
import dev.usetroupe.android.feature.chat.transcript.media.rememberMediaImage

/** Pictures, and what the reader turns over or opens to read, in the tool list. */
internal val ToolMedia: Map<String, CardDrawing> = drawings {
    draw("Image") {
        Picture(it.text("src"), it.text("alt"), it.number("aspectRatio") ?: WIDE_PICTURE, it.radius() ?: 12.dp, whole = it.text("fit") == "contain")
    }
    draw("YouTube") { Video(it) }
    draw("Flashcard") { Flashcard(it) }
    draw("Popover") { Popover(it) }
    // The card draws it over all of itself: [Confetti].
    draw("Celebration") { }
}

private const val WIDE_PICTURE = 16.0 / 9.0

/**
 * The picture an agent [written] once it has loaded, cropped to its frame or [whole]; a tap opens it. Until
 * then, and for one that cannot load, its frame and what it is of. Without a [ratio] it keeps its
 * own shape. [onOpen] replaces what a tap does; its caller says what the picture is of.
 */
@Composable
internal fun Picture(written: String, alt: String, ratio: Double?, radius: Dp, whole: Boolean, onOpen: (() -> Unit)? = null) {
    val colors = TroupeTheme.colors
    val actions = LocalMarkdownActions.current
    val place = LocalMediaPlace.current
    val src = remember(written, place) { mediaAddress(written, place) }
    val state = rememberMediaImage(src, TILE_IMAGE_PX)
    val image = (state as? MediaImageState.Ready)?.bitmap
    val failed = state as? MediaImageState.Failed
    val own = image?.takeIf { it.width > 0 && it.height > 0 }?.let { it.width.toDouble() / it.height }
        ?: (state as? MediaImageState.Loading)?.ratio?.toDouble()
        ?: failed?.takeIf { it.opens }?.let { LocalMediaLoader.current.ratio(src)?.toDouble() }
    val shape = RoundedCornerShape(radius)
    val name = alt.ifEmpty { "Image" }
    val words = failed?.let { mediaFailureText(name, it.why) } ?: name
    val open = onOpen ?: { actions.onMedia(listOf(ReplyMediaItem(ReplyMediaKind.Image, src, alt)), 0) }
    Box(
        Modifier
            .fillMaxWidth()
            .aspectRatio((ratio ?: own ?: WIDE_PICTURE).coerceIn(0.2, 5.0).toFloat())
            .clip(shape)
            .background(colors.muted.copy(alpha = 0.5f))
            .then(
                if (image != null || onOpen != null || failed?.why == MediaFailure.TooManyPixels) {
                    Modifier.clickable(interactionSource = null, indication = null, role = Role.Image, onClickLabel = "Open image", onClick = open)
                } else {
                    Modifier
                },
            )
            .semantics(mergeDescendants = true) { contentDescription = if (onOpen == null) words else name },
        contentAlignment = Alignment.Center,
    ) {
        if (image != null) {
            Image(image, contentDescription = null, modifier = Modifier.fillMaxSize(), contentScale = if (whole) ContentScale.Fit else ContentScale.Crop)
        } else if (onOpen == null) {
            Column(Modifier.padding(12.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Icon(TroupeIcons.ImageIcon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(20.dp))
                CardWords(words, TroupeTheme.typography.caption.copy(textAlign = TextAlign.Center), colors.mutedForeground, maxLines = 3)
            }
        }
    }
}

private val VideoId = Regex("[A-Za-z0-9_-]{11}")

/** The id in a YouTube address, or an id as written. */
internal fun videoId(written: String): String? {
    val video = written.trim()
    if (VideoId.matches(video)) return video
    val address = video.substringAfter("://")
    if ('/' !in address) return null
    val host = address.substringBefore('/').removePrefix("www.").removePrefix("m.")
    val rest = address.substringAfter('/')
    val id = when (host) {
        "youtu.be" -> rest
        "youtube.com", "youtube-nocookie.com" -> if (rest.substringBefore('/') in setOf("embed", "shorts", "live", "v")) {
            rest.substringAfter('/')
        } else {
            rest.split('?', '&').firstOrNull { it.startsWith("v=") }?.removePrefix("v=").orEmpty()
        }
        else -> return null
    }
    return id.split('?', '&', '#', '/').first().takeIf(VideoId::matches)
}

/** `YouTube`: the video's picture; a press opens it at YouTube. */
@Composable
private fun Video(element: CardElement) {
    val id = videoId(element.text("video")) ?: return CannotDraw("This video")
    val title = element.text("title").ifEmpty { "YouTube video" }
    val actions = LocalMarkdownActions.current
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Box(contentAlignment = Alignment.Center) {
            Picture("https://i.ytimg.com/vi/$id/hqdefault.jpg", "Play on YouTube: $title", WIDE_PICTURE, 12.dp, whole = false) {
                actions.onExternalLink("https://www.youtube.com/watch?v=$id")
            }
            PlayDisc()
        }
        CardWords(title, TroupeTheme.typography.caption, cardInk().quiet)
    }
}

/** A slot that takes words, a component, or a list of either. */
@Composable
private fun CardScope.Slot(element: CardElement, prop: String) {
    when (val value = element[prop]) {
        is CardValue.Items -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            opened(value.items).forEachIndexed { n, part -> key(n) { Draw(part, "$prop.$n") } }
        }
        is CardElement -> Draw(value, prop)
        null -> Unit
        else -> CardProse(value.words(), TroupeTheme.typography.body, cardInk().fore)
    }
}

/** `Flashcard`: one face at a time; a press turns it over. */
@Composable
private fun CardScope.Flashcard(element: CardElement) {
    val colors = TroupeTheme.colors
    val widget = page.widget(element, place)
    val turned = face.now().pick(widget, 0) == 1
    val prop = if (turned) "back" else "front"
    val shape = TroupeRadii.XlShape
    val hint = element.text("hint").takeIf { it.isNotEmpty() && !turned } ?: "Tap to flip"
    Column(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 160.dp)
            .clip(shape)
            .background(if (turned) colors.muted.copy(alpha = 0.4f) else colors.card)
            .border(TroupeHairline.Regular, colors.border, shape)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClickLabel = "Flip") {
                edit(CardEdit.Open(widget, if (turned) 0 else 1))
            }
            .semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }
            .padding(16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(Modifier.fillMaxWidth().heightIn(min = 92.dp), contentAlignment = Alignment.Center) {
            key(prop) {
                val shown = element[prop]
                if (shown is CardValue.Items || shown is CardElement) {
                    Slot(element, prop)
                } else {
                    CardWords(element.text(prop), titleStyle("lg").copy(textAlign = TextAlign.Center), colors.foreground)
                }
            }
        }
        CardWords(hint, TroupeTheme.typography.caption.copy(textAlign = TextAlign.Center), colors.mutedForeground)
    }
}

/** `Popover`: words that open more to read, in a bottom sheet. */
@Composable
private fun CardScope.Popover(element: CardElement) {
    val words = element.text("trigger")
    Box(
        Modifier.clickable(interactionSource = null, indication = null, role = Role.Button, onClickLabel = "Show details") { float(true) },
    ) {
        if (words.isEmpty()) Slot(element, "trigger") else CardWords(words, TroupeTheme.typography.body.copy(textDecoration = TextDecoration.Underline))
    }
    CardSheet(open = floats(), title = words.ifEmpty { "Details" }, onClose = { float(false) }) { Slot(element, "content") }
}
