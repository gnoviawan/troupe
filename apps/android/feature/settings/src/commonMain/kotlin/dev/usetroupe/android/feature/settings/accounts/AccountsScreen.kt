package dev.usetroupe.android.feature.settings.accounts

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.UsageBar
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.feature.settings.ComputerLead
import dev.usetroupe.android.feature.settings.SettingsCopy
import dev.usetroupe.android.feature.settings.SettingsListFrame
import dev.usetroupe.android.feature.settings.WatchOnlyCard
import dev.usetroupe.android.feature.settings.agents.AgentMark
import dev.usetroupe.android.feature.settings.agents.SecretActions
import dev.usetroupe.android.feature.settings.agents.SignInSheet
import dev.usetroupe.android.feature.settings.agents.stateLine

/** Settings, Accounts and usage: the logins of each agent that has several, and how much of each is used. */
@Composable
fun AccountsScreen(
    state: AccountsUiState,
    onBack: () -> Unit,
    onAskForAccess: () -> Unit,
    onOpenUrl: (String) -> Unit,
    secrets: SecretActions,
    onEvent: (AccountsEvent) -> Unit,
) {
    val computer = state.computer
    val canChange = computer?.canChange == true
    Box(Modifier.fillMaxSize()) {
        SettingsListFrame(
            AccountsCopy.TITLE,
            onBack,
            actions = {
                if (state.canAdd && canChange) HeaderAction(TroupeIcons.Plus, AccountsCopy.ADD, { onEvent(AccountsEvent.StartAdd) })
            },
        ) {
            if (computer == null) return@SettingsListFrame
            item { ComputerLead(computer) }
            item { WatchOnlyCard(computer.watch, onAskForAccess) }
            state.notice?.let { notice -> item { RowNote(notice, Modifier.semantics { liveRegion = LiveRegionMode.Polite }) } }
            when (val list = state.list) {
                AccountsList.Loading -> Unit
                AccountsList.Failed -> {
                    item { RowNote(AccountsCopy.FAILED) }
                    item { SheetRow(AccountsCopy.RETRY, onClick = { onEvent(AccountsEvent.Retry) }) }
                }
                AccountsList.TooOld -> item { RowNote(SettingsCopy.named(AccountsCopy.TOO_OLD, computer.name)) }
                is AccountsList.Ready -> {
                    if (list.providers.isEmpty()) item { RowNote(AccountsCopy.NONE) }
                    list.providers.forEach { provider(it, canChange, state.checking, onEvent) }
                }
            }
        }
        AccountSheets(state, canChange, onEvent)
        SheetHost(state.signIn) { SignInSheet(it, secrets) { event -> onEvent(AccountsEvent.InSignIn(event)) } }
        AccountQuestions(state.question, computer?.name.orEmpty(), onOpenUrl, onEvent)
    }
}

private fun LazyListScope.provider(shown: ProviderAccountsUi, canChange: Boolean, checking: String?, onEvent: (AccountsEvent) -> Unit) {
    val key = shown.provider.wire
    item(key = key) { ProviderLabel(shown) }
    items(shown.accounts, key = { "$key:${it.id}" }) { AccountRow(shown.provider, it, canChange, checking == it.id, onEvent) }
    if (shown.switchesAtLimit != null) {
        item(key = "$key-switch") {
            SheetSwitchRow(
                AccountsCopy.SWITCH,
                shown.switchesAtLimit,
                { onEvent(AccountsEvent.SetSwitch(shown.provider, it)) },
                subtitle = AccountsCopy.SWITCH_DETAIL,
                enabled = canChange,
            )
        }
    }
}

@Composable
private fun ProviderLabel(shown: ProviderAccountsUi) = Row(
    Modifier.fillMaxWidth().padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd, top = 18.dp, bottom = 3.dp),
    horizontalArrangement = Arrangement.spacedBy(8.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    AgentMark(shown.logo, 15.dp)
    Text(
        shown.provider.label,
        style = TroupeTheme.typography.sectionLabel,
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier.semantics { heading() },
    )
}

@Composable
private fun AccountRow(
    provider: AccountProvider,
    account: SettingsAccount,
    canChange: Boolean,
    checking: Boolean,
    onEvent: (AccountsEvent) -> Unit,
) = Column(Modifier.padding(bottom = 6.dp)) {
    val button: (@Composable () -> Unit)? = when {
        account.needsSignIn -> {
            { RowButton(AccountsCopy.SIGN_IN, canChange) { onEvent(AccountsEvent.SignIn(provider, account.id)) } }
        }
        !account.isDefault && account.canUse -> {
            { RowButton(AccountsCopy.USE, canChange) { onEvent(AccountsEvent.Use(provider, account.id)) } }
        }
        else -> null
    }
    SheetRow(
        account.name,
        // The check says so in the line that is there, and the accounts below stay.
        subtitle = if (checking) AccountsCopy.CHECKING else account.says?.let { stateLine(it, account.warns) },
        end = button,
        onClick = { onEvent(AccountsEvent.Open(provider, account.id)) },
    )
    account.windows.forEach { Window(it) }
    account.note?.let { RowNote(it) }
}

@Composable
private fun RowButton(label: String, enabled: Boolean, onClick: () -> Unit) =
    TroupeButton(label, onClick, size = TroupeButtonSize.PhoneSmall, variant = TroupeButtonVariant.Secondary, enabled = enabled)

@Composable
private fun Window(line: UsageLine) {
    val type = TroupeTheme.typography
    val colors = TroupeTheme.colors
    val title = @Composable { modifier: Modifier -> Text(line.title, modifier, style = type.listSecond.copy(lineHeight = 22.sp), color = colors.foreground) }
    val says = @Composable { Text(line.says, style = type.meta, color = colors.mutedForeground) }
    Column(Modifier.fillMaxWidth().padding(start = TroupeLayout.TextEdge, end = TroupeLayout.TextEdge, top = 4.dp, bottom = 10.dp)) {
        // The bar says all of it, so a screen reader stops here once.
        Box(Modifier.clearAndSetSemantics {}) {
            if (LocalDensity.current.fontScale >= 1.5f) {
                Column {
                    title(Modifier)
                    says()
                }
            } else {
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    title(Modifier.weight(1f))
                    says()
                }
            }
        }
        UsageBar(line.used, "${line.title}: ${line.says}", Modifier.padding(top = 8.dp), warn = line.warns)
    }
}
