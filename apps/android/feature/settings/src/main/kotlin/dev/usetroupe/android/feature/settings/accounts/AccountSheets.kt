package dev.usetroupe.android.feature.settings.accounts

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.Segment
import dev.usetroupe.android.core.design.SegmentOption
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.ConfirmSheet
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.SettingsField
import dev.usetroupe.android.feature.settings.agents.stateLine

@Composable
internal fun AccountSheets(state: AccountsUiState, canChange: Boolean, onEvent: (AccountsEvent) -> Unit) = SheetHost(state.sheet) { sheet ->
    when (sheet) {
        is AccountSheet.Open -> OpenAccount(sheet, canChange, onEvent)
        is AccountSheet.Add -> NameForm(AccountsCopy.ADD, sheet.name, sheet.saving, sheet.error, AccountsCopy.CONTINUE, onEvent) {
            if (sheet.offered.size > 1) {
                Segment(
                    sheet.offered.map { SegmentOption(it, it.label) },
                    sheet.provider,
                    { onEvent(AccountsEvent.PickProvider(it)) },
                    AccountsCopy.PROVIDER,
                    enabled = !sheet.saving,
                )
            }
            Text(AccountsCopy.NAME_NOTE, style = TroupeTheme.typography.listSecond, color = TroupeTheme.colors.mutedForeground)
        }
        is AccountSheet.Rename -> NameForm(AccountsCopy.RENAME_TITLE, sheet.name, sheet.saving, sheet.error, SettingsCopy.SAVE, onEvent) {}
    }
}

@Composable
private fun OpenAccount(sheet: AccountSheet.Open, canChange: Boolean, onEvent: (AccountsEvent) -> Unit) {
    val account = sheet.account
    val provider = sheet.provider
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(AccountsEvent.CloseSheet) },
        title = account.name,
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
    ) {
        account.says?.let { RowNote(stateLine(it, account.warns)) }
        if (!account.isDefault && account.canUse) {
            SheetRow(AccountsCopy.USE, icon = TroupeIcons.Check, enabled = canChange, onClick = { onEvent(AccountsEvent.Use(provider, account.id)) })
        }
        SheetRow(
            if (account.needsSignIn) AccountsCopy.SIGN_IN else AccountsCopy.EXPIRED,
            icon = TroupeIcons.KeyRound,
            enabled = canChange,
            onClick = { onEvent(AccountsEvent.SignIn(provider, account.id)) },
        )
        if (provider == AccountProvider.Antigravity && !account.needsSignIn) {
            SheetRow(AccountsCopy.CHECK_USAGE, icon = TroupeIcons.RefreshCw, enabled = canChange, onClick = { onEvent(AccountsEvent.CheckUsage(account.id)) })
        }
        SheetRow(AccountsCopy.RENAME, icon = TroupeIcons.Edit, enabled = canChange, onClick = { onEvent(AccountsEvent.StartRename) })
        if (!account.builtin) {
            SheetRow(AccountsCopy.REMOVE, icon = TroupeIcons.Trash2, danger = true, enabled = canChange, onClick = { onEvent(AccountsEvent.AskRemove) })
        }
    }
}

@Composable
private fun NameForm(
    title: String,
    name: String,
    saving: Boolean,
    error: String?,
    save: String,
    onEvent: (AccountsEvent) -> Unit,
    before: @Composable () -> Unit,
) = TroupeMobileSheet(
    visible = true,
    onDismissRequest = { onEvent(AccountsEvent.CloseSheet) },
    title = title,
    bodyPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 4.dp, bottom = 12.dp),
    footer = {
        TroupeButton(save, { onEvent(AccountsEvent.SaveName) }, Modifier.fillMaxWidth(), size = TroupeButtonSize.Phone, enabled = !saving)
    },
) {
    before()
    SettingsField(
        value = name,
        onValueChange = { onEvent(AccountsEvent.NameChange(it.take(AccountsCopy.MAX_NAME))) },
        label = AccountsCopy.NAME,
        placeholder = AccountsCopy.NAME,
        enabled = !saving,
        onSubmit = { onEvent(AccountsEvent.SaveName) },
    )
    ButtonRow {
        AccountsCopy.SUGGESTIONS.forEach {
            TroupeButton(it, { onEvent(AccountsEvent.NameChange(it)) }, size = TroupeButtonSize.Phone, variant = TroupeButtonVariant.Secondary, enabled = !saving)
        }
    }
    error?.let {
        Text(
            it,
            style = TroupeTheme.typography.listSecond,
            color = TroupeTheme.colors.destructive,
            modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        )
    }
}

@Composable
internal fun AccountQuestions(question: AccountQuestion?, computer: String, onOpenUrl: (String) -> Unit, onEvent: (AccountsEvent) -> Unit) {
    // What was asked stays readable while its sheet leaves.
    val remove = lastOf(question as? AccountQuestion.Remove)
    ConfirmSheet(
        visible = question is AccountQuestion.Remove,
        onDismissRequest = { onEvent(AccountsEvent.CloseQuestion) },
        question = AccountsCopy.REMOVE_TITLE.replace("{name}", remove?.account?.name.orEmpty()),
        confirmLabel = AccountsCopy.REMOVE_CONFIRM,
        onConfirm = { onEvent(AccountsEvent.Confirm) },
        message = remove?.let { removeText(it, computer) },
        destructive = true,
    )
    val switch = lastOf(question as? AccountQuestion.SwitchAtLimit)
    ConfirmSheet(
        visible = question is AccountQuestion.SwitchAtLimit,
        onDismissRequest = { onEvent(AccountsEvent.CloseQuestion) },
        question = AccountsCopy.SWITCH_TITLE.replace("{name}", switch?.provider?.label.orEmpty()),
        confirmLabel = AccountsCopy.SWITCH_CONFIRM,
        onConfirm = { onEvent(AccountsEvent.Confirm) },
        message = switch?.let { "${AccountsCopy.switchRisk(it.provider)}\n\n${AccountsCopy.SWITCH_SHARED_RISK}" },
        body = switch?.let {
            {
                TroupeButton(
                    AccountsCopy.SWITCH_READ,
                    { onOpenUrl(AccountsCopy.switchDocs(it.provider)) },
                    size = TroupeButtonSize.PhoneSmall,
                    variant = TroupeButtonVariant.Ghost,
                    leadingIcon = TroupeIcons.ExternalLink,
                    modifier = Modifier.padding(horizontal = LocalTextEdge.current - TroupeButtonSize.PhoneSmall.horizontalPadding),
                )
            }
        },
    )
}

@Composable
private fun <T : Any> lastOf(value: T?): T? {
    val last = remember { arrayOfNulls<Any>(1) }
    if (value != null) last[0] = value
    @Suppress("UNCHECKED_CAST")
    return last[0] as T?
}

/** What happens to the login, to the chats and projects on it, and to new chats. */
internal fun removeText(remove: AccountQuestion.Remove, computer: String): String = listOfNotNull(
    AccountsCopy.REMOVE_LOGIN.replace("{computer}", computer),
    AccountsCopy.REMOVE_CHATS,
    when (remove.projects) {
        0 -> null
        1 -> AccountsCopy.REMOVE_ONE_PROJECT
        else -> AccountsCopy.REMOVE_PROJECTS.replace("{count}", "${remove.projects}")
    },
    remove.next?.let { (if (it.needsSignIn) AccountsCopy.REMOVE_NEXT_SIGNED_OUT else AccountsCopy.REMOVE_NEXT).replace("{name}", it.name) },
).joinToString(" ")
