package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.MultiContentMeasurePolicy
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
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
 * the ways on. On a short screen the sentence shrinks and goes, then the title. The buttons stay.
 */
@Composable
internal fun LimitTray(limit: ComposerNotice.Limit, onEvent: (ComposerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.listSecond
    val words = Modifier.padding(start = TroupeLayout.RaisedInset - 14.dp)
    Layout(
        contents = listOf(
            {
                CompositionLocalProvider(LocalTextEdge provides TroupeLayout.RaisedInset) {
                    CardTitle(limit.title, words, mark = RowMark.Dot(colors.destructive, "Stopped"))
                }
            },
            { Text(limit.text, style = style, color = colors.mutedForeground, modifier = words.padding(top = 1.dp).cardScroll()) },
            {
                ButtonRow {
                    limit.way?.let { way ->
                        TroupeButton(
                            way.label(String::shortened),
                            onClick = { onEvent(way.event) },
                            size = TroupeButtonSize.Phone,
                            enabled = !limit.busy && way !is LimitWay.Moving,
                            modifier = Modifier.semantics { contentDescription = way.label { it } },
                        )
                    }
                    TroupeButton(
                        "Other agent",
                        onClick = { onEvent(ComposerEvent.Picker(ModelPickerEvent.Open)) },
                        variant = TroupeButtonVariant.Secondary,
                        size = TroupeButtonSize.Phone,
                        enabled = !limit.busy && limit.way !is LimitWay.Moving,
                    )
                }
            },
        ),
        modifier = Modifier
            .fillMaxWidth()
            .testTag("limit-card")
            .hairlineBottom(colors.border)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = 14.dp, top = 14.dp, end = 14.dp, bottom = 12.dp),
        measurePolicy = LimitPolicy(style),
    )
}

/** A part that does not fit is measured all the same and not placed ([measureIfItFits]). */
private data class LimitPolicy(private val words: TextStyle) : MultiContentMeasurePolicy {
    override fun MeasureScope.measure(measurables: List<List<Measurable>>, constraints: Constraints): MeasureResult {
        val (titles, texts, buttons) = measurables.map { it.single() }
        val wide = Constraints(maxWidth = constraints.maxWidth)
        val gap = 12.dp.roundToPx()
        val answers = buttons.measure(wide)
        var left = constraints.maxHeight.coerceAtMost(MAX_ROOM) - answers.height - gap
        val title = titles.measure(wide).takeIf { it.height <= left }
        left -= title?.height ?: 0
        val text = texts.measure(wide.copy(maxHeight = left.coerceIn(0, CardBodyMax.roundToPx()))).takeIf { title != null && left >= lineOf(words) }
        val over = title?.let { it.height + (text?.height ?: 0) + gap } ?: 0
        return layout(constraints.maxWidth, over + answers.height) {
            title?.placeRelative(0, 0)
            text?.placeRelative(0, title?.height ?: 0)
            answers.placeRelative(0, over)
        }
    }

    override fun IntrinsicMeasureScope.minIntrinsicHeight(measurables: List<List<IntrinsicMeasurable>>, width: Int): Int =
        measurables.last().single().minIntrinsicHeight(width)
}

private fun LimitWay.label(name: (String) -> String): String = when (this) {
    is LimitWay.Account -> "Go on with ${name(this.name)}"
    is LimitWay.Moving -> "Moving to ${name(this.name)}…"
    LimitWay.Retry -> "Try again"
    LimitWay.Reopen -> "Open again"
    LimitWay.SignIn -> "Sign in"
}

/** An account can be named by a long email: its start and its domain tell it apart. */
internal fun String.shortened(): String = if (length <= 28) this else "${take(13)}…${takeLast(14)}"

private val LimitWay.event: ComposerEvent
    get() = when (this) {
        is LimitWay.Account, is LimitWay.Moving -> ComposerEvent.GoOn
        LimitWay.Retry -> ComposerEvent.RetryTurn
        LimitWay.Reopen -> ComposerEvent.ResumeChat
        LimitWay.SignIn -> ComposerEvent.Picker(ModelPickerEvent.OpenAccounts)
    }
