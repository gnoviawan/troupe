package dev.usetroupe.android.feature.settings.accounts

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.model.AccountProvider

/**
 * Which login of [provider] a project's chats start on.
 *
 * @param accounts every one that can be picked
 * @param own the one it chose; null while it follows the one new chats use
 */
@Immutable
data class ProjectAccountUi(val provider: AccountProvider, val accounts: List<SettingsAccount>, val own: SettingsAccount? = null)

/** @param open the provider whose choice is open */
@Immutable
data class ProjectAccountsUiState(
    val rows: List<ProjectAccountUi> = emptyList(),
    val open: ProjectAccountUi? = null,
    val notice: String? = null,
)

sealed interface ProjectAccountsEvent {
    data class Open(val provider: AccountProvider) : ProjectAccountsEvent

    /** @param accountId null for the one new chats use */
    data class Pick(val provider: AccountProvider, val accountId: String?) : ProjectAccountsEvent

    data object Close : ProjectAccountsEvent
}

/** The rows of a project's page, one for each agent with more than one account. */
@Composable
fun ProjectAccountRows(state: ProjectAccountsUiState, canChange: Boolean, onEvent: (ProjectAccountsEvent) -> Unit) {
    state.rows.forEach { row ->
        SheetRow(
            AccountsCopy.PROJECT_ACCOUNT.replace("{name}", row.provider.label),
            subtitle = row.own?.name ?: AccountsCopy.PROJECT_DEFAULT,
            chevron = canChange,
            onClick = { onEvent(ProjectAccountsEvent.Open(row.provider)) }.takeIf { canChange },
        )
    }
    state.notice?.let { RowNote(it) }
}

@Composable
fun ProjectAccountSheet(state: ProjectAccountsUiState, onEvent: (ProjectAccountsEvent) -> Unit) = SheetHost(state.open) { row ->
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ProjectAccountsEvent.Close) },
        title = AccountsCopy.PROJECT_ACCOUNT.replace("{name}", row.provider.label),
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
    ) {
        RowNote(AccountsCopy.PROJECT_NOTE)
        SheetRow(
            AccountsCopy.PROJECT_DEFAULT,
            subtitle = row.accounts.firstOrNull { it.isDefault }?.name,
            selected = row.own == null,
            onClick = { onEvent(ProjectAccountsEvent.Pick(row.provider, null)) },
        )
        row.accounts.forEach { account ->
            SheetRow(
                account.name,
                subtitle = account.says,
                selected = row.own?.id == account.id,
                enabled = account.canUse,
                reason = AccountsCopy.SIGNED_OUT,
                onClick = { onEvent(ProjectAccountsEvent.Pick(row.provider, account.id)) },
            )
        }
    }
}
