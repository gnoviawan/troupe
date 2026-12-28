package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetRow

/**
 * Your computers, empty (a-no-computers): why the list is empty, one "Add a computer" under it, the
 * live watch for a new computer, and the account with Sign out so a wrong account is never a dead
 * end. Archived computers stay restorable below.
 */
@Composable
fun NoComputersScreen(state: NoComputersUiState, onEvent: (NoComputersEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    ConnectScaffold(
        title = ConnectCopy.YOUR_COMPUTERS,
        actions = {
            Box(
                Modifier
                    .size(48.dp)
                    .clip(TroupeRadii.Full)
                    .clickable(role = Role.Button) { onEvent(NoComputersEvent.OpenSettings) }
                    .semantics { contentDescription = ConnectCopy.ACCOUNT_AND_SETTINGS },
                contentAlignment = Alignment.Center,
            ) {
                Avatar(state.login, size = 32.dp)
            }
        },
        footer = {
            Row(
                Modifier.fillMaxWidth().padding(start = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(
                    text = emphasized(ConnectCopy.signedInAs(state.login)),
                    style = type.listSecond,
                    color = colors.mutedForeground,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                TroupeButton(
                    text = ConnectCopy.SIGN_OUT,
                    onClick = { onEvent(NoComputersEvent.SignOut) },
                    variant = TroupeButtonVariant.Secondary,
                    size = TroupeButtonSize.Phone,
                )
            }
        },
        contentPadding = PaddingValues(0.dp),
    ) {
        Column(
            Modifier.fillMaxWidth().padding(start = 40.dp, end = 40.dp, top = 96.dp, bottom = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(
                text = ConnectCopy.NO_COMPUTERS_TITLE,
                style = type.listTitle.copy(fontWeight = FontWeight.Medium),
                color = colors.foreground,
                textAlign = TextAlign.Center,
                modifier = Modifier.semantics { heading() },
            )
            Spacer(Modifier.height(4.dp))
            ConnectBody(text = ConnectCopy.noComputersBody(state.login), textAlign = TextAlign.Center)
            Spacer(Modifier.height(16.dp))
            TroupeButton(ConnectCopy.ADD_A_COMPUTER, { onEvent(NoComputersEvent.AddComputer) }, size = TroupeButtonSize.Phone)
            if (state.watching) {
                Spacer(Modifier.height(24.dp))
                WatchingRow(ConnectCopy.watching(state.login))
            }
        }
        if (state.archived.isNotEmpty()) {
            SectionLabel(ConnectCopy.ARCHIVED)
            state.archived.forEach { row ->
                SheetRow(row.name, icon = TroupeIcons.Monitor, end = {
                    TroupeButton(
                        text = ConnectCopy.RESTORE,
                        onClick = { onEvent(NoComputersEvent.Restore(row.id)) },
                        variant = TroupeButtonVariant.Secondary,
                        size = TroupeButtonSize.Phone,
                        modifier = Modifier.semantics { contentDescription = ConnectCopy.restore(row.name) },
                    )
                })
            }
        }
    }
}
