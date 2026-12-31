package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.CollectionInfo
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.collectionInfo
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardEdit
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardEntry
import dev.usetroupe.android.core.cards.CardPlan
import dev.usetroupe.android.core.cards.CardRun
import dev.usetroupe.android.core.cards.CardSlot
import dev.usetroupe.android.core.cards.CardStep
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.words
import dev.usetroupe.android.core.design.INTER_NUMERIC_FEATURES
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeTheme

/** Tables of the standard list. */
internal val ReportTables: Map<String, CardDrawing> = drawings {
    draw("Table") { ByColumn(it) }
    draw("EditableTable") { Edited(it) }
    draw("EntityList") { Entities(it) }
}

/** `Table`, written column by column. */
@Composable
private fun CardScope.ByColumn(element: CardElement) {
    val columns = element.elements("columns", "Col")
    if (columns.isEmpty()) return
    val rows = remember(element) {
        val count = columns.maxOf { it.items("data").size }
        List(count) { row -> columns.map { cellOf(it.items("data").getOrNull(row) ?: CardValue.Null) } }
    }
    TableRows(columns.map { it.text("label") }, rows) { row, column ->
        val cell = rows[row][column]
        if (cell is CardElement && cell.name == CELL) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                cell.children.forEachIndexed { n, part -> key(n) { Draw(part, "$row.$column.$n") } }
            }
        } else {
            Draw(cell, "$row.$column")
        }
    }
}

/** Stands for a cell with several components. */
private const val CELL = "Cell"

/** A cell as the table takes it: one component, or words. A `TextContent` is its words. */
internal fun cellOf(value: CardValue): CardValue = when {
    value is CardElement && value.name == "TextContent" -> CardValue.Text(value.text("text"))
    value !is CardValue.Items -> value
    value.items.any { cellOf(it) is CardElement } -> CardElement(CELL, mapOf("children" to value))
    else -> CardValue.Text(value.items.map { cellOf(it).words() }.filter(String::isNotEmpty).joinToString())
}

/** The rows of an `EditableTable` that draw; each cell is a control. */
private const val MAX_EDITED = 60

/** One cell of an `EditableTable`: what it held at first, and what it holds now. */
internal class EditedCell(val slot: CardSlot.Own, val row: String, val head: String, val kind: String, val was: CardValue, val now: CardValue) {
    val changed: Boolean get() = now != was

    /** What the change says in the message that sends it. */
    val entry: CardEntry get() = CardEntry("$row, $head", "${now.words()} (was ${was.words()})")
}

/** The cells of [rows] under [columns], with what the reader [entered] in them. */
internal fun editedCells(
    widget: String,
    columns: List<CardValue.Fields>,
    rows: List<CardValue.Fields>,
    entered: (CardSlot.Own) -> CardValue?,
): List<List<EditedCell>> = rows.map { row ->
    val id = row.text("id")
    val values = (row["values"] as? CardValue.Items)?.items.orEmpty()
    columns.mapIndexed { n, column ->
        val slot = CardSlot.Own("$widget#$id.$n")
        val was = held(values.getOrNull(n) ?: CardValue.Null, number = column.text("type") == "number")
        EditedCell(slot, id, column.text("header").ifEmpty { column.text("key") }, column.text("type"), was, entered(slot) ?: was)
    }
}

/** A cell as its column's type holds it. */
private fun held(value: CardValue, number: Boolean): CardValue =
    if (number && value is CardValue.Text) value.value.trim().toDoubleOrNull()?.takeIf(Double::isFinite)?.let(CardValue::Num) ?: CardValue.Null else value

/**
 * `EditableTable`: each cell a control, and once one changed, a bar to send the changes or put them
 * back.
 */
@Composable
private fun CardScope.Edited(element: CardElement) {
    val columns = element.fields("columns")
    if (columns.isEmpty()) return
    val widget = page.widget(element, place)
    // What the reader sent last is what the next change is measured from.
    val sent = CardSlot.Own("$widget#sent")
    val rows = ((face.now().entered(sent) ?: element["data"]) as? CardValue.Items)?.items.orEmpty().filterIsInstance<CardValue.Fields>()
    val cells = editedCells(widget, columns, rows) { face.now().entered(it) }
    val changes = cells.flatten().filter { it.changed }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        val shown = remember(element, rows) { cells.take(MAX_EDITED).map { line -> line.mapIndexed { n, cell -> control(cell, columns[n]) } } }
        TableRows(columns.map { it.text("header") }, shown) { row, column ->
            Box(Modifier.widthIn(min = widthOf(columns[column])).fillMaxWidth()) {
                // No form around it: a table sends its own changes.
                val control = shown[row][column]
                val scope = CardScope(face, "$place.$row.$column")
                when (columns[column].text("type")) {
                    "select" -> scope.Select(control, scope.field(control), choices(control, "options"))
                    "date-single" -> scope.DateInput(control, scope.field(control))
                    else -> scope.TextInput(control, scope.field(control), lines = 1)
                }
            }
        }
        if (rows.size > MAX_EDITED) CardWords("The first $MAX_EDITED of ${rows.size} rows.", TroupeTheme.typography.caption, cardInk().quiet)
        if (changes.isNotEmpty()) {
            ChangesBar(
                count = changes.size,
                onReset = { changes.forEach { edit(CardEdit.Write(it.slot, it.was)) } },
                onSave = if (streaming) null else fun() {
                    val after = rows.mapIndexed { n, row -> CardValue.Fields(row.fields + ("values" to CardValue.Items(cells[n].map { it.now }))) }
                    edit(CardEdit.Write(sent, CardValue.Items(after)))
                    CardScope(face, place).press(saving(element.text("name"), changes.map { it.entry }))
                },
            )
        }
    }
}

private fun CardScope.saving(name: String, entries: List<CardEntry>): CardRun {
    val message = if (name.isEmpty()) "Save changes" else "Save changes to $name"
    return CardRun(page.card, page.program, CardPlan(listOf(CardStep.ToAssistant(message))), message, entries, checks = false)
}

private fun widthOf(column: CardValue.Fields): Dp =
    ((column["width"] as? CardValue.Num)?.value?.takeIf(Double::isFinite)?.coerceIn(64.0, 480.0) ?: if (column.text("type") == "number") 96.0 else 160.0).dp

/** The control of [cell], keeping its value where the table looks for it. */
private fun control(cell: EditedCell, column: CardValue.Fields): CardElement = CardElement(
    name = "Input",
    props = mapOf(
        "value" to cell.was,
        "type" to CardValue.Text(if (cell.kind == "number" || cell.kind == "url") cell.kind else "text"),
        "placeholder" to CardValue.Text(cell.head),
        "options" to (column["options"] ?: CardValue.Null),
    ),
    statement = cell.slot.place,
)

@Composable
private fun ChangesBar(count: Int, onReset: () -> Unit, onSave: (() -> Unit)?) {
    FlowRow(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
        itemVerticalAlignment = Alignment.CenterVertically,
    ) {
        CardWords(
            if (count == 1) "1 cell changed" else "$count cells changed",
            TroupeTheme.typography.caption,
            cardInk().quiet,
            Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
        )
        TroupeButton("Reset", onClick = onReset, variant = TroupeButtonVariant.Ghost)
        TroupeButton("Save changes", onClick = { onSave?.invoke() }, enabled = onSave != null)
    }
}

/** `EntityList`: names on the left, their values on the right. */
@Composable
private fun Entities(element: CardElement) {
    val small = element.text("size") == "small"
    fun edge(prop: String) = listOfNotNull((element[prop] as? CardValue.Fields)?.takeUnless { small }?.let { it to true })
    val lines = edge("header") + element.fields("rows").map { it to false } + edge("footer")
    val type = TroupeTheme.typography
    Column(Modifier.fillMaxWidth().semantics { collectionInfo = CollectionInfo(lines.size, 2) }) {
        lines.forEachIndexed { n, (line, strong) ->
            if (n > 0) Box(Modifier.fillMaxWidth().height(TroupeHairline.Regular).background(TroupeTheme.colors.border))
            val style = if (strong) type.button else type.body
            Row(
                Modifier.fillMaxWidth().semantics(mergeDescendants = true) { }.padding(vertical = if (small) 4.dp else 8.dp),
                horizontalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                CardWords(line.text("left"), style, if (strong) cardInk().fore else cardInk().quiet, Modifier.weight(1f))
                CardWords(
                    line.text("right"),
                    (if (line.text("rightVariant") == "number") style.copy(fontFeatureSettings = INTER_NUMERIC_FEATURES) else style).copy(textAlign = TextAlign.End),
                    modifier = Modifier.widthIn(max = 200.dp),
                )
            }
        }
    }
}
