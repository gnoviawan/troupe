package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardField
import dev.usetroupe.android.core.cards.CardText
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.words
import dev.usetroupe.android.core.design.INTER_NUMERIC_FEATURES
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.YearMonth
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.time.format.TextStyle
import java.time.temporal.WeekFields
import java.util.Locale

/** `2026-12-24`, or null for anything else. */
internal fun dayOf(written: String): LocalDate? = runCatching { LocalDate.parse(written.trim()) }.getOrNull()

/** `DatePicker`: a day, picked from a month in a bottom sheet. */
@Composable
internal fun CardScope.DateInput(element: CardElement, field: CardField) {
    val held = dayOf(entered(field).words())
    DayField(
        held = held,
        label = field.label,
        hint = "Pick a date",
        problem = field.problem,
        first = dayOf(element.text("min")),
        last = dayOf(element.text("max")),
        open = floats(),
        onOpen = ::float,
    ) { enter(field, CardValue.Text(it.toString())) }
}

/** A field that holds one day between [first] and [last], and its calendar while [open]. */
@Composable
internal fun DayField(
    held: LocalDate?,
    label: String,
    hint: String,
    problem: String?,
    first: LocalDate?,
    last: LocalDate?,
    open: Boolean,
    onOpen: (Boolean) -> Unit,
    onPick: (LocalDate) -> Unit,
) {
    val locale = LocalConfiguration.current.locales[0]
    Labelled(label, problem) {
        OpenerField(
            words = held?.format(DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(locale)),
            hint = hint,
            label = label,
            wrong = problem != null,
            onOpen = { onOpen(true) },
        ) { Icon(TroupeIcons.Calendar, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(16.dp)) }
    }
    CardSheet(open = open, title = label.ifEmpty { hint }, onClose = { onOpen(false) }) {
        val today = remember { dayOf(CardText.today()) ?: LocalDate.now() }
        MonthOfDays(held, today, first, last, locale) {
            onPick(it)
            onOpen(false)
        }
    }
}

/** The weeks of [month], from [first] day of the week on; null before its first day and after its last. */
internal fun weeksOf(month: YearMonth, first: DayOfWeek): List<List<LocalDate?>> {
    val before = (month.atDay(1).dayOfWeek.value - first.value + 7) % 7
    val days = List<LocalDate?>(before) { null } + (1..month.lengthOfMonth()).map(month::atDay)
    return days.chunked(7).map { week -> week + List(7 - week.size) { null } }
}

@Composable
private fun MonthOfDays(held: LocalDate?, today: LocalDate, first: LocalDate?, last: LocalDate?, locale: Locale, onPick: (LocalDate) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val inRange = { day: LocalDate -> (first == null || day >= first) && (last == null || day <= last) }
    var month by remember { mutableStateOf(YearMonth.from(held ?: today.let { if (first != null && it < first) first else if (last != null && it > last) last else it })) }
    val starts = remember(locale) { WeekFields.of(locale).firstDayOfWeek }
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        CardWords(
            month.format(DateTimeFormatter.ofPattern("LLLL yyyy", locale)),
            type.sheetTitle,
            modifier = Modifier.weight(1f).semantics {
                heading()
                liveRegion = LiveRegionMode.Polite
            },
        )
        TroupeIconButton(
            TroupeIcons.ChevronLeft,
            "Month before",
            onClick = { month = month.minusMonths(1) },
            size = 48.dp,
            enabled = first == null || month > YearMonth.from(first),
        )
        TroupeIconButton(
            TroupeIcons.ChevronRight,
            "Month after",
            onClick = { month = month.plusMonths(1) },
            size = 48.dp,
            enabled = last == null || month < YearMonth.from(last),
        )
    }
    Column(Modifier.fillMaxWidth().selectableGroup()) {
        Row(Modifier.fillMaxWidth().clearAndSetSemantics {}, horizontalArrangement = Arrangement.SpaceBetween) {
            repeat(7) {
                CardWords(
                    starts.plus(it.toLong()).getDisplayName(TextStyle.NARROW, locale),
                    type.caption.copy(textAlign = TextAlign.Center),
                    colors.mutedForeground,
                    Modifier.weight(1f),
                )
            }
        }
        // Always six weeks tall, so the sheet does not jump from month to month.
        val weeks = weeksOf(month, starts)
        (weeks + List(6 - weeks.size) { List<LocalDate?>(7) { null } }).forEach { week ->
            Row(Modifier.fillMaxWidth().height(48.dp)) {
                week.forEach { day ->
                    Box(Modifier.weight(1f).height(48.dp), contentAlignment = Alignment.Center) {
                        if (day != null) Day(day, picked = day == held, today = day == today, enabled = inRange(day), locale, onPick)
                    }
                }
            }
        }
    }
}

@Composable
private fun Day(day: LocalDate, picked: Boolean, today: Boolean, enabled: Boolean, locale: Locale, onPick: (LocalDate) -> Unit) {
    val colors = TroupeTheme.colors
    val spoken = remember(day, locale) { day.format(DateTimeFormatter.ofLocalizedDate(FormatStyle.FULL).withLocale(locale)) }
    Box(
        Modifier
            .size(44.dp)
            .clip(TroupeRadii.LgShape)
            .background(colors.foreground.copy(alpha = if (picked) 0.10f else 0f))
            .then(if (today) Modifier.border(TroupeHairline.Regular, colors.fieldBorder, TroupeRadii.LgShape) else Modifier)
            .selectable(picked, interactionSource = null, indication = null, enabled = enabled, role = Role.Button) { onPick(day) }
            .semantics { contentDescription = if (today) "Today, $spoken" else spoken },
        contentAlignment = Alignment.Center,
    ) {
        CardWords(
            "${day.dayOfMonth}",
            TroupeTheme.typography.body.copy(fontFeatureSettings = INTER_NUMERIC_FEATURES),
            if (enabled) colors.foreground else colors.disabledForeground,
            Modifier.clearAndSetSemantics {},
        )
    }
}
