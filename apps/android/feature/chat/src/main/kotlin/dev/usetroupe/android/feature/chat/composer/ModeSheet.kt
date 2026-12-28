package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/** The mode sheet's title. */
const val MODE_TITLE = "How much can it do alone?"

/** Every mode of the agent with what it may do then. A pick closes the sheet; one that never asks needs a yes first. */
@Composable
internal fun ModeSheet(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    val path = picker.path.filter { it is ModelSheetRoute.ConfirmBypass }
    TroupeMobileSheet(
        visible = picker.sheetOpen && ModelSheetRoute.Mode in picker.path,
        onDismissRequest = { onEvent(ModelPickerEvent.Close) },
        title = if (path.isEmpty()) MODE_TITLE else "${picker.launcherModes.firstOrNull { it.id == path.confirmed }?.title ?: "This mode"}?",
        path = path.map { it.key },
        onBack = { onEvent(ModelPickerEvent.Back) },
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
    ) { route ->
        if (route == null) Modes(picker, onEvent) else Confirm(picker, modeId = route.substringAfter('='), onEvent)
    }
}

private val List<ModelSheetRoute>.confirmed: String? get() = (lastOrNull() as? ModelSheetRoute.ConfirmBypass)?.value

@Composable
private fun Modes(picker: ModelPickerState, onEvent: (ModelPickerEvent) -> Unit) {
    val option = picker.modeOption ?: return
    picker.launcherModes.forEach { mode ->
        val choice = option.choices.first { it.value == mode.id }
        SheetRow(
            title = mode.title,
            subtitle = mode.detail,
            icon = modeIcon(picker.modeAgent, mode.id),
            warning = mode.risky || mode.unknown,
            selected = mode.id == option.value,
            enabled = picker.enabled && !choice.unavailable,
            onClick = { onEvent(optionPick(option, mode.id, picker.modeAgent) ?: ModelPickerEvent.Close) },
            modifier = Modifier.testTag("picker-choice-${mode.id}"),
        )
    }
}

@Composable
private fun Confirm(picker: ModelPickerState, modeId: String, onEvent: (ModelPickerEvent) -> Unit) {
    val option = picker.modeOption ?: return
    val mode = picker.launcherModes.firstOrNull { it.id == modeId } ?: return
    RowNote("${picker.agentName} will edit files and run any command on ${picker.computer ?: "the computer"} without asking. Use it only in a folder you can lose.")
    ButtonRow(Modifier.padding(start = 20.dp, top = 10.dp, end = 20.dp)) {
        TroupeButton(
            mode.chip,
            onClick = { onEvent(ModelPickerEvent.SetOption(option.id, modeId)) },
            variant = TroupeButtonVariant.Destructive,
            size = TroupeButtonSize.Phone,
            enabled = picker.enabled,
            modifier = Modifier.testTag("picker-bypass-confirm"),
        )
        TroupeButton("Cancel", onClick = { onEvent(ModelPickerEvent.Back) }, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone)
    }
}
