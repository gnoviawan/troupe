package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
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
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * Your computers, empty (a-no-computers): why the list is empty, the live watch for a new computer,
 * one primary "Add a computer", and the account line with Sign out so a wrong account is never a
 * dead end. Archived computers stay restorable below the empty state.
 */
@Composable
fun NoComputersScreen(state: NoComputersUiState, onEvent: (NoComputersEvent) -> Unit) {
    val colors = TroupeTheme.colors
    ConnectScaffold(
        topBar = {
            Spacer(Modifier.weight(1f))
            Box(
                Modifier
                    .size(48.dp)
                    .clip(TroupeRadii.Full)
                    .clickable(role = Role.Button) { onEvent(NoComputersEvent.OpenSettings) }
                    .semantics { contentDescription = ConnectCopy.ACCOUNT_AND_SETTINGS },
                contentAlignment = Alignment.Center,
            ) {
                Avatar(state.login, size = 36.dp)
            }
        },
        footer = {
            GateButton(
                text = ConnectCopy.ADD_A_COMPUTER,
                onClick = { onEvent(NoComputersEvent.AddComputer) },
                leadingIcon = TroupeIcons.Plus,
            )
            Row(
                Modifier.fillMaxWidth().padding(top = 6.dp).padding(start = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Avatar(state.login, size = 28.dp)
                Text(
                    text = emphasized(ConnectCopy.signedInAs(state.login)),
                    style = TroupeTheme.typography.body,
                    color = colors.mutedForeground,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                TroupeButton(
                    text = ConnectCopy.SIGN_OUT,
                    onClick = { onEvent(NoComputersEvent.SignOut) },
                    variant = TroupeButtonVariant.Ghost,
                    size = TroupeButtonSize.Touch,
                )
            }
        },
    ) {
        Spacer(Modifier.height(8.dp))
        ConnectHeading(ConnectCopy.YOUR_COMPUTERS, TitleSize.Page)
        Spacer(Modifier.height(10.dp))
        ConnectBody(ConnectCopy.YOUR_COMPUTERS_BODY)
        Spacer(Modifier.weight(1f))
        Column(
            Modifier.fillMaxWidth().padding(vertical = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            IconTile(TroupeIcons.Monitor)
            Spacer(Modifier.height(18.dp))
            Text(
                text = ConnectCopy.NO_COMPUTERS_TITLE,
                style = TroupeTheme.typography.body.copy(fontSize = 17.sp, lineHeight = 24.sp, fontWeight = FontWeight.SemiBold),
                color = colors.foreground,
                textAlign = TextAlign.Center,
                modifier = Modifier.semantics { heading() },
            )
            Spacer(Modifier.height(6.dp))
            ConnectBody(
                text = ConnectCopy.noComputersBody(state.login),
                textAlign = TextAlign.Center,
                modifier = Modifier.widthIn(max = 300.dp),
            )
            if (state.watching) {
                Spacer(Modifier.height(20.dp))
                WatchingRow(ConnectCopy.watching(state.login))
            }
        }
        Spacer(Modifier.weight(1f))
        if (state.archived.isNotEmpty()) {
            ArchivedComputers(state.archived, onRestore = { onEvent(NoComputersEvent.Restore(it)) })
        }
    }
}

@Composable
private fun ArchivedComputers(rows: List<HostRowUi>, onRestore: (String) -> Unit) {
    val colors = TroupeTheme.colors
    Column(Modifier.fillMaxWidth().padding(bottom = 8.dp)) {
        ConnectLabel(ConnectCopy.ARCHIVED, heading = true)
        rows.forEach { row ->
            Row(
                Modifier.fillMaxWidth().heightIn(min = 48.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Icon(TroupeIcons.Monitor, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
                Text(
                    text = row.name,
                    style = TroupeTheme.typography.body,
                    color = colors.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                TroupeButton(
                    text = ConnectCopy.RESTORE,
                    onClick = { onRestore(row.id) },
                    variant = TroupeButtonVariant.Secondary,
                    size = TroupeButtonSize.Touch,
                    modifier = Modifier.semantics { contentDescription = ConnectCopy.restore(row.name) },
                )
            }
        }
    }
}
