package dev.usetroupe.android.feature.chat.composer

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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme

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

private val FieldShape = RoundedCornerShape(12.dp)
private val PickShape = RoundedCornerShape(12.dp)

/**
 * The form card (v2 `D3`): the agent's message as the question, then each field with its label
 * above a 48dp, radius-12 input at 16sp on `background` with a hairline edge. Choices are pick
 * rows that fill `foreground` 10%; a yes/no field is a switch row. Save is the one primary, Skip
 * the secondary (it declines, as `ElicitationPrompt.tsx` does). A URL request shows the page
 * with Open and Done instead.
 */
@Composable
internal fun ElicitationPrompt(form: ElicitationForm, onEvent: (ElicitationEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(
        Modifier
            .fillMaxWidth()
            .testTag("elicitation-card")
            .decisionChrome()
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = 14.dp, end = 14.dp, top = 14.dp, bottom = 14.dp),
    ) {
        Text(
            form.message,
            style = type.row.copy(fontSize = 15.sp, lineHeight = 22.sp),
            fontWeight = FontWeight.Medium,
            color = colors.foreground,
            modifier = Modifier.semantics { heading() },
        )
        val url = form.url
        if (url != null) {
            Text(
                url,
                style = type.code.copy(fontSize = 13.sp, lineHeight = 19.sp),
                color = colors.secondaryForeground,
                modifier = Modifier
                    .padding(top = 10.dp, bottom = 12.dp)
                    .fillMaxWidth()
                    .background(colors.muted, RoundedCornerShape(10.dp))
                    .padding(horizontal = 12.dp, vertical = 10.dp),
            )
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                DecisionButton("Open", ComposerButtonStyle.Secondary, Modifier.weight(1f)) { onEvent(ElicitationEvent.OpenUrl(url)) }
                DecisionButton("Done", ComposerButtonStyle.Primary, Modifier.weight(1f), enabled = !form.submitting) { onEvent(ElicitationEvent.Save) }
            }
            return@Column
        }
        val screen = LocalConfiguration.current.screenHeightDp.dp
        Column(Modifier.heightIn(max = min(screen * 0.5f, 440.dp)).verticalScroll(rememberScrollState())) {
            form.fields.forEach { field -> FieldBlock(form, field, onEvent) }
        }
        Row(Modifier.fillMaxWidth().padding(top = 14.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            DecisionButton("Save", ComposerButtonStyle.Primary, Modifier.weight(1f), enabled = form.canSave) { onEvent(ElicitationEvent.Save) }
            DecisionButton("Skip", ComposerButtonStyle.Secondary, Modifier.weight(1f), enabled = !form.submitting) { onEvent(ElicitationEvent.Skip) }
        }
    }
}

/** v2 `.flab` over the input: 14sp muted, 10dp above and 6dp below. */
@Composable
private fun FieldBlock(form: ElicitationForm, field: FormFieldUi, onEvent: (ElicitationEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val value = form.values[field.name]
    if (field.kind == FieldKind.Bool) {
        val on = (value as? FieldValue.Flag)?.on ?: false
        Row(
            Modifier
                .fillMaxWidth()
                .padding(top = 10.dp)
                .heightIn(min = 48.dp)
                .clickable(interactionSource = null, indication = null, role = Role.Switch) { onEvent(ElicitationEvent.SetFlag(field.name, !on)) },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(field.label, style = type.row.copy(fontSize = 15.sp), color = colors.foreground)
                field.description?.let { Text(it, style = type.caption.copy(fontSize = 13.sp), color = colors.mutedForeground) }
            }
            Switch(checked = on, onCheckedChange = null)
        }
        return
    }
    Text(
        if (field.required) field.label else "${field.label} (optional)",
        style = type.row.copy(fontSize = 14.sp),
        color = colors.mutedForeground,
        modifier = Modifier.padding(top = 10.dp, bottom = 6.dp),
    )
    field.description?.let {
        Text(it, style = type.caption.copy(fontSize = 13.sp), color = colors.mutedForeground, modifier = Modifier.padding(bottom = 6.dp))
    }
    when (field.kind) {
        FieldKind.Choice, FieldKind.MultiChoice -> {
            val picks = (value as? FieldValue.Picks)?.values.orEmpty()
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                field.options.forEach { option ->
                    PickRow(option, picked = option.value in picks, multi = field.kind == FieldKind.MultiChoice) {
                        onEvent(ElicitationEvent.Pick(field.name, option.value))
                    }
                }
            }
        }
        else -> TextFieldBox(field, (value as? FieldValue.Typed)?.text.orEmpty(), form.fieldError(field).takeIf { value != null }) {
            onEvent(ElicitationEvent.SetText(field.name, it))
        }
    }
}

@Composable
private fun TextFieldBox(field: FormFieldUi, text: String, error: String?, onText: (String) -> Unit) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.field.copy(fontSize = 16.sp, color = colors.foreground)
    Box(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .background(colors.background, FieldShape)
            .border(0.5.dp, if (error != null) colors.destructive else colors.input, FieldShape)
            .padding(horizontal = 14.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        BasicTextField(
            value = text,
            onValueChange = onText,
            singleLine = true,
            textStyle = style,
            cursorBrush = SolidColor(colors.foreground),
            keyboardOptions = KeyboardOptions(
                keyboardType = when (field.kind) {
                    FieldKind.Number -> KeyboardType.Decimal
                    FieldKind.Integer -> KeyboardType.Number
                    else -> KeyboardType.Text
                },
            ),
            // Distinct from the label text above so a screen reader and a test both find the input.
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = fieldDescription(field) },
        )
    }
    error?.let { Text(it, style = TroupeTheme.typography.caption, color = colors.destructive, modifier = Modifier.padding(top = 4.dp)) }
}

/** The input's accessibility name: "<label> field". */
internal fun fieldDescription(field: FormFieldUi): String = "${field.label} field"

@Composable
private fun PickRow(option: QuestionOption, picked: Boolean, multi: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .background(if (picked) colors.foreground.copy(alpha = 0.10f) else Color.Transparent, PickShape)
            .clickable(interactionSource = null, indication = null, role = if (multi) Role.Checkbox else Role.RadioButton, onClick = onClick)
            .semantics { selected = picked }
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(option.label, style = type.row.copy(fontSize = 15.sp, lineHeight = 21.sp), color = colors.foreground)
            option.description?.let { Text(it, style = type.caption.copy(fontSize = 13.sp, lineHeight = 18.sp), color = colors.mutedForeground) }
        }
        if (multi && picked) Icon(TroupeIcons.Check, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(16.dp))
    }
}
