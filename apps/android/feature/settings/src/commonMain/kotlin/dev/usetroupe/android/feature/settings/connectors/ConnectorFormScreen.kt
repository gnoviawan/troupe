package dev.usetroupe.android.feature.settings.connectors

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.feature.settings.SettingsPageFrame
import dev.usetroupe.android.feature.settings.WatchOnlyCard
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.connectors.ConnectorsCopy.of

/** "Add with a link": the address of a server, its name and its key. */
@Composable
fun AddLinkScreen(computer: SettingsComputer?, form: ConnectorForm, onBack: () -> Unit, onAskForAccess: () -> Unit, onEvent: (FormEvent) -> Unit) =
    FormPage(ConnectorsCopy.WITH_LINK, ConnectorsCopy.REVIEW, computer, form, onBack, onAskForAccess, onEvent) {
        AddressField(computer, form, onEvent)
        NameField(form, onEvent)
        KeyField(computer, form, onEvent)
        FieldHelp(ConnectorsCopy.COMMAND_NOT_LINK, modifier = Modifier.padding(top = 16.dp))
    }

/** "Address and keys" of a connector. A saved key is never shown: it stays, goes or is replaced. */
@Composable
fun EditConnectorScreen(computer: SettingsComputer?, form: ConnectorForm, onBack: () -> Unit, onAskForAccess: () -> Unit, onEvent: (FormEvent) -> Unit) =
    FormPage(ConnectorsCopy.ADDRESS, ConnectorsCopy.SAVE, computer, form, onBack, onAskForAccess, onEvent) {
        NameField(form, onEvent)
        AddressField(computer, form, onEvent)
        KeyField(computer, form, onEvent)
        if (form.otherHeaders.isNotEmpty()) {
            FieldHelp(ConnectorsCopy.ALSO_SENDS.replace("{names}", form.otherHeaders.joinToString()).of(computer?.name), modifier = Modifier.padding(top = 10.dp))
        }
    }

@Composable
private fun FormPage(
    title: String,
    submit: String,
    computer: SettingsComputer?,
    form: ConnectorForm,
    onBack: () -> Unit,
    onAskForAccess: () -> Unit,
    onEvent: (FormEvent) -> Unit,
    fields: @Composable () -> Unit,
) {
    val canChange = computer?.canChange == true
    Box(Modifier.fillMaxSize()) {
        SettingsPageFrame(
            title,
            onBack,
            footer = {
                TroupeButton(
                    submit,
                    { onEvent(FormEvent.Submit) },
                    enabled = canChange && !form.saving,
                    size = TroupeButtonSize.Phone,
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 10.dp),
                )
            },
        ) {
            WatchOnlyCard(computer?.watch, onAskForAccess)
            form.problem?.let { problem ->
                StateCard(TroupeIcons.AlertCircle, TroupeTheme.colors.destructive, problem)
            }
            Column(Modifier.fillMaxWidth().padding(FormSides)) { fields() }
        }
        SheetHost(form.review) { review ->
            ReviewSheet(review, onApprove = { onEvent(FormEvent.Approve) }, onDismiss = { onEvent(FormEvent.CloseReview) })
        }
    }
}

@Composable
private fun AddressField(computer: SettingsComputer?, form: ConnectorForm, onEvent: (FormEvent) -> Unit) = ConnectorField(
    label = ConnectorsCopy.FIELD_ADDRESS,
    value = form.address,
    onValueChange = { onEvent(FormEvent.Address(it)) },
    placeholder = "https://mcp.example.com",
    help = ConnectorsCopy.FIELD_ADDRESS_HOW.of(computer?.name),
    problem = form.addressProblem,
    coversKey = true,
    keyboard = KeyboardType.Uri,
)

@Composable
private fun NameField(form: ConnectorForm, onEvent: (FormEvent) -> Unit) = ConnectorField(
    label = ConnectorsCopy.FIELD_NAME,
    value = form.name,
    onValueChange = { onEvent(FormEvent.Name(it)) },
    placeholder = form.nameHint,
    problem = form.nameProblem,
)

@Composable
private fun KeyField(computer: SettingsComputer?, form: ConnectorForm, onEvent: (FormEvent) -> Unit) {
    ConnectorField(
        label = ConnectorsCopy.FIELD_KEY,
        value = form.key,
        onValueChange = { onEvent(FormEvent.Key(it)) },
        placeholder = if (form.keySaved && !form.dropKey) ConnectorsCopy.FIELD_KEY_SAVED else ConnectorsCopy.FIELD_KEY_HINT,
        icon = TroupeIcons.KeyRound,
        help = when {
            form.dropKey -> ConnectorsCopy.KEY_DROPPED
            form.keyIsVariable -> ConnectorsCopy.FIELD_KEY_VARIABLE.of(computer?.name)
            else -> ConnectorsCopy.FIELD_KEY_HOW.of(computer?.name)
        },
        problem = form.keyProblem,
        secret = true,
        onDone = { onEvent(FormEvent.Submit) },
    )
    if (form.keySaved && form.key.isEmpty()) {
        TroupeButton(
            if (form.dropKey) ConnectorsCopy.KEEP_KEY else ConnectorsCopy.DROP_KEY,
            { onEvent(FormEvent.DropKey(!form.dropKey)) },
            variant = TroupeButtonVariant.Secondary,
            size = TroupeButtonSize.PhoneSmall,
            modifier = Modifier.padding(start = 8.dp, top = 10.dp).semantics { liveRegion = LiveRegionMode.Polite },
        )
    }
}
