package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.work.formatTokens

/**
 * The account a chat runs on and what is left of it, in words. [name] is what somebody typed and can be
 * an email: show it, never log it.
 */
@Immutable
data class AccountUse(
    val name: String,
    /** "5-hour limit, 71% used, resets 18:40", or why that is not known. */
    val words: String,
    /** 0 to 1; null when there is nothing to draw. */
    val used: Float? = null,
    /** The limit is close. */
    val near: Boolean = false,
) {
    override fun toString(): String = "AccountUse(used=$used, near=$near)"
}

/** "62k of 200k used"; a window that is nearly full says so, in the warning colour too. */
internal fun contextWords(meter: ContextMeter): String {
    fun count(tokens: Long) = formatTokens(tokens.toDouble()).removeSuffix(" tok")
    return "${count(meter.used)} of ${count(meter.size)} used" + if (meter.warning) ", $NEARLY_FULL" else ""
}

private const val NEARLY_FULL = "nearly full"

/** How full the context of a running chat is: one line that stands under the list of models. */
@Composable
internal fun ContextRow(meter: ContextMeter, enabled: Boolean, onCompact: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Row(
        modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = 12.dp).testTag("picker-context"),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).semantics(mergeDescendants = true) {}) {
            Text("Context", style = TroupeTheme.typography.listTitle.copy(fontWeight = FontWeight.Normal), color = colors.foreground)
            Text(contextWords(meter).warned(NEARLY_FULL), style = TroupeTheme.typography.meta, color = colors.mutedForeground)
        }
        if (meter.canCompact) TroupeButton("Compact", onCompact, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.PhoneSmall, enabled = enabled)
    }
}

/** This text with [part] in the warning colour. */
@Composable
internal fun String.warned(part: String): AnnotatedString {
    val at = indexOf(part)
    val ink = TroupeTheme.colors.warning
    return buildAnnotatedString {
        if (at < 0) return@buildAnnotatedString append(this@warned)
        append(this@warned.take(at))
        withStyle(SpanStyle(color = ink)) { append(part) }
        append(this@warned.drop(at + part.length))
    }
}
