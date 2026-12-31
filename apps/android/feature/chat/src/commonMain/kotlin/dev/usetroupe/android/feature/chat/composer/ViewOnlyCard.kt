package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.CardTitle
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.raised

/** What the view-only card says and offers, per request state (mockup `c-view-only` notes). */
@Immutable
data class ViewOnlyCopy(
    val title: String,
    val body: String,
    /** The six-digit code, spaced "482 913", while a request waits. */
    val code: String? = null,
    /** Null: no button (the host takes no requests from this device). */
    val action: String? = null,
    /** Ask again after a refusal is the quieter secondary button. */
    val actionPrimary: Boolean = true,
    val actionEnabled: Boolean = true,
)

fun viewOnlyCopy(card: ViewOnlyCard): ViewOnlyCopy {
    val host = card.hostName
    val watching = "$host lets this phone watch. Sending, approving and stopping stay off until $host says yes."
    return when (val request = card.request) {
        ChangesRequest.Available -> ViewOnlyCopy("View only on this phone", watching, action = ASK)
        ChangesRequest.Asking -> ViewOnlyCopy("View only on this phone", watching, action = "Asking…", actionEnabled = false)
        ChangesRequest.Unavailable -> ViewOnlyCopy(
            "View only on this phone",
            "$host lets this phone watch. Its owner can let this phone make changes in Settings on $host.",
        )
        is ChangesRequest.Requested -> ViewOnlyCopy(
            "Waiting for $host",
            "Approve this phone on $host. Check that it shows the same code.",
            code = request.code?.let(::spacedCode),
        )
        is ChangesRequest.Refused -> ViewOnlyCopy(
            "$host said no",
            request.reason,
            action = "Ask again".takeIf { request.canAskAgain },
            actionPrimary = false,
        )
    }
}

/** "482913" reads as "482 913"; other shapes stay as they are. */
fun spacedCode(code: String): String = if (code.length == 6 && code.all(Char::isDigit)) "${code.take(3)} ${code.drop(3)}" else code

private const val ASK = "Ask to make changes"

/**
 * The card that replaces the composer on a view-only link: what is off and why, a locked input, and one
 * action. `+`, the model, Send and Stop are hidden, not dimmed.
 */
@Composable
internal fun ViewOnlyComposer(card: ViewOnlyCard, onEvent: (ComposerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val copy = viewOnlyCopy(card)
    Column(
        Modifier
            .fillMaxWidth()
            .testTag("view-only-card")
            .raised(TroupeRadii.DockShape)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = 14.dp, end = 14.dp, top = 14.dp, bottom = 12.dp),
    ) {
        Column(Modifier.padding(start = 6.dp)) {
            CardTitle(copy.title)
            DecisionNote(copy.body)
            copy.code?.let {
                Text(it, style = type.command.copy(fontSize = 16.sp, lineHeight = 24.sp), color = colors.foreground, modifier = Modifier.padding(top = 6.dp))
            }
        }
        Row(
            Modifier
                .padding(top = 12.dp, bottom = if (copy.action != null) 10.dp else 0.dp)
                .fillMaxWidth()
                .heightIn(min = 44.dp)
                .background(colors.muted, TroupeRadii.ButtonShape)
                .padding(horizontal = 14.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(TroupeIcons.Lock, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
            Text("Messages are off on this phone", style = type.sheetRowTitle, color = colors.mutedForeground)
        }
        copy.action?.let { label ->
            DecisionButton(label, Modifier.fillMaxWidth(), primary = copy.actionPrimary, enabled = copy.actionEnabled) { onEvent(ComposerEvent.AskToMakeChanges) }
        }
    }
}
