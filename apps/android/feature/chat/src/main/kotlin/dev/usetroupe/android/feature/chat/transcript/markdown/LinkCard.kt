package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow

/**
 * The title and favicon of a link (`LinkPreview`, `src/shared/types/ipc.types.ts:323-339`), the
 * `data` of `POST /link/preview` (`src-tauri/src/web/link_preview_api.rs`). [icon] is the decoded
 * `iconDataUri`.
 */
@Immutable
data class LinkPreview(val url: String, val title: String?, val siteName: String?, val icon: ImageBitmap? = null)

/**
 * Resolves link previews for the transcript. The app's implementation posts `/link/preview` once
 * per URL and caches the answer; `null` means "show the plain link", as on the PWA
 * (`link-preview-api.ts`). [peek] answers a cached result without waiting, so a card that scrolls
 * back into view does not flash its fallback.
 */
interface LinkPreviews {
    fun peek(url: String): LinkPreview?

    suspend fun load(url: String): LinkPreview?
}

/** No host to ask: every card shows its fallback. */
object NoLinkPreviews : LinkPreviews {
    override fun peek(url: String): LinkPreview? = null

    override suspend fun load(url: String): LinkPreview? = null
}

val LocalLinkPreviews = staticCompositionLocalOf<LinkPreviews> { NoLinkPreviews }

/** What a link card shows: the preview's title and host, or the full URL until (or unless) one arrives. */
internal data class LinkCardText(val title: String, val host: String?, val fullUrl: Boolean)

/** The card's two lines for [url] with [preview] (null: the full URL, never cut, PLAN.md C1.3). */
internal fun linkCardText(url: String, preview: LinkPreview?): LinkCardText {
    val host = hostOf(preview?.url ?: url)
    val title = preview?.title?.trim()?.takeIf { it.isNotEmpty() }
    return if (title == null) LinkCardText(url, null, fullUrl = true) else LinkCardText(title, preview?.siteName?.trim()?.takeIf { it.isNotEmpty() } ?: host, fullUrl = false)
}

/** The host of an http(s) URL without `www.`, or null. */
internal fun hostOf(url: String): String? {
    val rest = url.substringAfter("://", missingDelimiterValue = "").takeIf { it.isNotEmpty() } ?: return null
    val authority = rest.substringBefore('/').substringBefore('?').substringBefore('#').substringAfterLast('@')
    val host = authority.substringBefore(':').lowercase().removePrefix("www.")
    return host.ifEmpty { null }
}

/** A paragraph that is one bare link and nothing else reads as a card (v2 E1 "Checked against:"). */
internal fun standaloneLink(block: MdParagraph): String? {
    val inlines = block.inlines.filterNot { it is MdText && it.text.isBlank() }
    return when (val only = inlines.singleOrNull()) {
        is MdUrlChip -> only.url
        is MdLink -> only.href.takeIf { !only.incomplete && (it.startsWith("https://") || it.startsWith("http://")) && only.children.plainText() == it }
        else -> null
    }
}

/**
 * v2 `.lk`: 10x12 padding, 14dp radius, the card surface; a 32dp favicon well (8dp radius,
 * `muted`), then the title 15/20 medium on one line and the host 13/18 muted. Without a preview the
 * title is the full URL, wrapping. Tap confirms, then opens, like any link.
 */
@Composable
internal fun LinkCard(url: String, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val previews = LocalLinkPreviews.current
    val actions = LocalMarkdownActions.current
    var preview by remember(url, previews) { mutableStateOf(previews.peek(url)) }
    LaunchedEffect(url, previews) {
        if (preview == null) preview = previews.load(url)
    }
    val text = linkCardText(url, preview)
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .cardSurface(LinkCardShape)
            .clip(LinkCardShape)
            .clickable(role = Role.Button, onClickLabel = "Open link") { actions.onExternalLink(url) }
            .semantics(mergeDescendants = true) { contentDescription = listOfNotNull(text.title, text.host).joinToString(", ") }
            .padding(horizontal = 12.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier.size(32.dp).clip(RoundedCornerShape(8.dp)).background(colors.muted),
            contentAlignment = Alignment.Center,
        ) {
            val icon = preview?.icon
            if (icon != null) {
                Image(icon, contentDescription = null, modifier = Modifier.size(16.dp))
            } else {
                Icon(TroupeIcons.Globe, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(16.dp))
            }
        }
        Column(Modifier.weight(1f)) {
            Text(
                text.title,
                style = TroupeTheme.typography.body.copy(fontSize = 15.sp, lineHeight = 20.sp, fontWeight = if (text.fullUrl) FontWeight.Normal else FontWeight.Medium),
                color = colors.foreground,
                maxLines = if (text.fullUrl) Int.MAX_VALUE else 1,
                overflow = if (text.fullUrl) TextOverflow.Clip else TextOverflow.Ellipsis,
            )
            text.host?.let {
                Text(it, style = TroupeTheme.typography.caption.copy(fontSize = 13.sp, lineHeight = 18.sp), color = colors.mutedForeground, maxLines = 1)
            }
        }
    }
}

private val LinkCardShape = RoundedCornerShape(14.dp)

/**
 * v2 `--s-card`: a 0.5dp `border` ring on `card` in dark; the light theme's layered card shadow
 * (`TroupeShadows.composer` carries that exact stack in light and nothing in dark).
 */
@Composable
internal fun Modifier.cardSurface(shape: Shape): Modifier {
    val colors = TroupeTheme.colors
    return if (colors.isDark) {
        background(colors.card, shape).border(TroupeHairline.Thin, colors.border, shape)
    } else {
        troupeShadow(TroupeTheme.shadows.composer, shape, colors.card)
    }
}
