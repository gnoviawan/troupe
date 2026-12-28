package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.ScrollBox
import dev.usetroupe.android.core.design.SwitchTrack
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.cards.visible

/** What a form field takes (`acp/events.rs` `ElicitationField.kind`). */
enum class FieldKind { Text, Number, Integer, Bool, Choice, MultiChoice }

@Immutable
data class FormFieldUi(
    val name: String,
    val label: String,
    val kind: FieldKind,
    val required: Boolean = false,
    val description: String? = null,
    val options: List<QuestionOption> = emptyList(),
)

/** One field's answer so far. */
@Immutable
sealed interface FieldValue {
    data class Typed(val text: String) : FieldValue
    data class Flag(val on: Boolean) : FieldValue
    data class Picks(val values: Set<String>) : FieldValue
}

/**
 * An MCP elicitation the agent waits on (`ElicitationPrompt.tsx`): a form of [fields], or a page
 * at [url] to finish in the browser. [values] are this phone's answers so far.
 */
@Immutable
data class ElicitationForm(
    val requestId: String,
    val message: String,
    val fields: List<FormFieldUi> = emptyList(),
    val url: String? = null,
    val values: Map<String, FieldValue> = emptyMap(),
    val submitting: Boolean = false,
) {
    /** Save is on once every required field has an answer and every number parses. */
    val canSave: Boolean get() = !submitting && fields.all { field -> fieldError(field) == null }

    /** Why [field] blocks Save, or null. */
    fun fieldError(field: FormFieldUi): String? {
        val value = values[field.name]
        val empty = when (value) {
            null -> true
            is FieldValue.Typed -> value.text.isBlank()
            is FieldValue.Flag -> false
            is FieldValue.Picks -> value.values.isEmpty()
        }
        if (empty) return if (field.required && field.kind != FieldKind.Bool) "Required" else null
        val text = (value as? FieldValue.Typed)?.text?.trim() ?: return null
        return when (field.kind) {
            FieldKind.Number -> if (text.toDoubleOrNull() == null) "Enter a number" else null
            FieldKind.Integer -> if (text.toLongOrNull() == null) "Enter a whole number" else null
            else -> null
        }
    }
}

/** Edits are local ([reduce]); [Save], [Skip] and [OpenUrl] go to the host or the browser. */
sealed interface ElicitationEvent {
    data class SetText(val name: String, val text: String) : ElicitationEvent
    data class SetFlag(val name: String, val on: Boolean) : ElicitationEvent
    data class Pick(val name: String, val value: String) : ElicitationEvent
    data object Save : ElicitationEvent
    data object Skip : ElicitationEvent
    data class OpenUrl(val url: String) : ElicitationEvent
}

fun ElicitationForm.reduce(event: ElicitationEvent): ElicitationForm = when (event) {
    is ElicitationEvent.SetText -> copy(values = values + (event.name to FieldValue.Typed(event.text)))
    is ElicitationEvent.SetFlag -> copy(values = values + (event.name to FieldValue.Flag(event.on)))
    is ElicitationEvent.Pick -> {
        val field = fields.firstOrNull { it.name == event.name }
        val before = (values[event.name] as? FieldValue.Picks)?.values.orEmpty()
        val after = if (field?.kind == FieldKind.MultiChoice) {
            if (event.value in before) before - event.value else before + event.value
        } else {
            setOf(event.value)
        }
        copy(values = values + (event.name to FieldValue.Picks(after)))
    }
    ElicitationEvent.Save, ElicitationEvent.Skip, is ElicitationEvent.OpenUrl -> this
}

private val FieldShape = RoundedCornerShape(13.dp)

/**
 * The form an MCP server asks for: its message as the title, the fields, Save and Skip, which declines. A page
 * to finish in the browser has Open and Done instead. [typing] leaves the blue to Send.
 */
@Composable
internal fun ElicitationPrompt(form: ElicitationForm, onEvent: (ElicitationEvent) -> Unit, typing: Boolean = false) {
    val url = form.url
    val gate = rememberAnswerGate(form.requestId)
    fun answer(event: ElicitationEvent) = gate.answer { onEvent(event) }
    DecisionCard(
        tag = "elicitation-card",
        buttons = {
            ButtonRow {
                if (url != null) {
                    DecisionButton("Open") { gate.open { onEvent(ElicitationEvent.OpenUrl(url)) } }
                    DecisionButton("Done", primary = !typing, enabled = !form.submitting) { answer(ElicitationEvent.Save) }
                } else {
                    DecisionButton("Save", primary = !typing, enabled = form.canSave) { answer(ElicitationEvent.Save) }
                    DecisionButton("Skip", enabled = !form.submitting) { answer(ElicitationEvent.Skip) }
                }
            }
        },
    ) {
        ScrollBox(maxHeight = Dp.Unspecified) {
            Column(Modifier.fillMaxWidth().padding(DecisionSides)) {
                DecisionTitle(form.message)
                if (url != null) {
                    Text(visible(url), style = TroupeTheme.typography.command, color = TroupeTheme.colors.foreground, modifier = Modifier.padding(top = 9.dp))
                }
                form.fields.forEach { field -> FieldBlock(form, field, onEvent) }
            }
        }
    }
}

/** A label over its field; a yes or no is one row that is a switch. */
@Composable
private fun FieldBlock(form: ElicitationForm, field: FormFieldUi, onEvent: (ElicitationEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val value = form.values[field.name]
    if (field.kind == FieldKind.Bool) {
        val on = (value as? FieldValue.Flag)?.on ?: false
        val press = remember { MutableInteractionSource() }
        Row(
            Modifier
                .fillMaxWidth()
                .padding(top = 6.dp)
                .heightIn(min = 48.dp)
                .toggleable(value = on, interactionSource = press, indication = null, role = Role.Switch) { onEvent(ElicitationEvent.SetFlag(field.name, it)) },
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(visible(field.label), style = type.sheetRowTitle, color = colors.foreground)
                field.description?.let { Text(visible(it), style = type.listSecond, color = colors.mutedForeground) }
            }
            SwitchTrack(on, enabled = true, press)
        }
        return
    }
    Text(
        visible(if (field.required) field.label else "${field.label} (optional)"),
        style = type.listSecond,
        color = colors.secondaryForeground,
        modifier = Modifier.padding(top = 10.dp, bottom = 5.dp),
    )
    field.description?.let {
        Text(visible(it), style = type.listSecond, color = colors.mutedForeground, modifier = Modifier.padding(bottom = 5.dp))
    }
    when (field.kind) {
        FieldKind.Choice, FieldKind.MultiChoice -> {
            val picks = (value as? FieldValue.Picks)?.values.orEmpty()
            val multi = field.kind == FieldKind.MultiChoice
            field.options.forEach { option ->
                OptionRow(option, selected = option.value in picks, multi = multi) { onEvent(ElicitationEvent.Pick(field.name, option.value)) }
            }
        }
        else -> DecisionField(
            text = (value as? FieldValue.Typed)?.text.orEmpty(),
            description = fieldDescription(field),
            error = form.fieldError(field).takeIf { value != null },
            keyboard = when (field.kind) {
                FieldKind.Number -> KeyboardType.Decimal
                FieldKind.Integer -> KeyboardType.Number
                else -> KeyboardType.Text
            },
        ) { onEvent(ElicitationEvent.SetText(field.name, it)) }
    }
}

/**
 * One line to type in, on `muted`. [description] is its name for a screen reader, apart from the label over it.
 * A [secret] shows dots, and the keyboard learns nothing from it.
 */
@Composable
internal fun DecisionField(
    text: String,
    description: String,
    error: String? = null,
    keyboard: KeyboardType = KeyboardType.Text,
    secret: Boolean = false,
    hint: String? = null,
    onText: (String) -> Unit,
) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 46.dp)
            .background(colors.muted, FieldShape)
            .then(if (error == null) Modifier else Modifier.border(1.dp, colors.destructive, FieldShape))
            .padding(horizontal = 14.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        if (text.isEmpty() && hint != null) Text(hint, style = TroupeTheme.typography.field, color = colors.mutedForeground, maxLines = 1)
        BasicTextField(
            value = text,
            onValueChange = onText,
            singleLine = true,
            textStyle = TroupeTheme.typography.field.copy(color = colors.foreground),
            cursorBrush = SolidColor(colors.foreground),
            visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
            keyboardOptions = if (secret) KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password) else KeyboardOptions(keyboardType = keyboard),
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = description },
        )
    }
    error?.let { Text(it, style = TroupeTheme.typography.listSecond, color = colors.destructive, modifier = Modifier.padding(top = 4.dp)) }
}

/** The input's accessibility name: "<label> field". */
internal fun fieldDescription(field: FormFieldUi): String = "${field.label} field"
