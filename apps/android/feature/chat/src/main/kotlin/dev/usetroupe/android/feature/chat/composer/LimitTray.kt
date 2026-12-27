package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.CardTitle
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.RowMark
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom

/**
 * The first rows of the composer card while the chat stands at a usage limit: which one, until when, and
 * the ways on. The sentence gives way on a short screen, the buttons do not.
 */
@Composable
internal fun LimitTray(limit: ComposerNotice.Limit, onEvent: (ComposerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.listSecond
    Column(
        Modifier
            .fillMaxWidth()
            .testTag("limit-card")
            .hairlineBottom(colors.border)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = 14.dp, top = 14.dp, end = 14.dp, bottom = 12.dp),
    ) {
        val words = Modifier.padding(start = TroupeLayout.RaisedInset - 14.dp)
        CompositionLocalProvider(LocalTextEdge provides TroupeLayout.RaisedInset) {
            CardTitle(limit.title, words, mark = RowMark.Dot(colors.destructive, "Stopped"))
        }
        Text(
            limit.text,
            style = style,
            color = colors.mutedForeground,
            modifier = words
                .padding(top = 1.dp)
                .weight(1f, fill = false)
                .leastHeight(text = style)
                .heightIn(max = CardBodyMax)
                .cardScroll(),
        )
        DecisionButtons(Modifier.padding(top = 12.dp)) {
            limit.way?.let { way ->
                TroupeButton(way.label, onClick = { onEvent(way.event) }, size = TroupeButtonSize.Phone, enabled = !limit.busy && way !is LimitWay.Moving)
            }
            TroupeButton(
                "Other agent",
                onClick = { onEvent(ComposerEvent.Picker(ModelPickerEvent.Open)) },
                variant = TroupeButtonVariant.Secondary,
                size = TroupeButtonSize.Phone,
                enabled = !limit.busy && limit.way !is LimitWay.Moving,
            )
        }
    }
}

private val LimitWay.label: String
    get() = when (this) {
        is LimitWay.Account -> "Go on with $name"
        is LimitWay.Moving -> "Moving to $name…"
        LimitWay.Retry -> "Try again"
        LimitWay.Reopen -> "Open again"
    }

private val LimitWay.event: ComposerEvent
    get() = when (this) {
        is LimitWay.Account, is LimitWay.Moving -> ComposerEvent.GoOn
        LimitWay.Retry -> ComposerEvent.RetryTurn
        LimitWay.Reopen -> ComposerEvent.ResumeChat
    }
