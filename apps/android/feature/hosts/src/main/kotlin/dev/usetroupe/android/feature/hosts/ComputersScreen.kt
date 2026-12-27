package dev.usetroupe.android.feature.hosts

import androidx.compose.runtime.Composable
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow

object ComputersCopy {
    const val TITLE = "Computers"
    const val ADD = "Add a computer"
    const val ARCHIVED = "Archived"
    const val THIS_PHONE = "This phone"
    const val PLAIN_LAN = "Allow plain LAN connections"
    const val PLAIN_LAN_DETAIL = "Unencrypted http:// on your own network"
    const val EMPTY = "No computers yet. Add one to start."
    const val GONE = "This computer is no longer on this phone."

    const val NAME = "Name"
    const val NAME_FIELD = "Computer name"
    const val STATUS = "Status"
    const val ROUTE = "Route"
    const val PAIRED = "Paired"
    const val USE = "Use this computer"
    const val RESTORE = "Move back to your computers"
    const val COPY_LOG = "Copy connection log"
    const val COPY_LOG_DETAIL = "Paste it into a bug report"
    const val COPIED = "Copied"
    const val REMOVE = "Remove this computer"
    const val REMOVE_SHORT = "Remove"
    const val SAVE = "Save"
    const val CANCEL = "Cancel"

    fun forgets(name: String): String = "This phone forgets it. Your chats stay on $name."
    fun removeTitle(name: String): String = "Remove $name?"
    fun removeMessage(name: String): String = "This phone forgets it. Your chats stay on $name, and you can pair it again."
}

/**
 * Settings › Computers (mockup `s-pcs`): every saved computer, a tap opens its own page, and how this
 * phone connects to all of them.
 */
@Composable
fun ComputersScreen(
    state: HostPickerUiState,
    plainLan: Boolean,
    onPlainLan: (Boolean) -> Unit,
    onBack: () -> Unit,
    onAdd: () -> Unit,
    onOpen: (id: String) -> Unit,
) {
    HostsPage(
        title = ComputersCopy.TITLE,
        onBack = onBack,
        actions = { HeaderAction(TroupeIcons.Plus, ComputersCopy.ADD, onAdd) },
    ) {
        state.error?.let { RowNote(it) }
        if (state.hosts.isEmpty() && state.archived.isEmpty() && !state.loading) RowNote(ComputersCopy.EMPTY)
        state.hosts.forEach { ComputerRow(it) { onOpen(it.id) } }
        if (state.archived.isNotEmpty()) {
            SectionLabel(ComputersCopy.ARCHIVED)
            state.archived.forEach { ComputerRow(it) { onOpen(it.id) } }
        }
        SectionLabel(ComputersCopy.THIS_PHONE)
        SheetSwitchRow(ComputersCopy.PLAIN_LAN, plainLan, onPlainLan, subtitle = ComputersCopy.PLAIN_LAN_DETAIL)
    }
}

@Composable
private fun ComputerRow(row: HostRowUi, onClick: () -> Unit) {
    val line = HostsLogic.computerLine(row)
    SheetRow(
        title = row.name,
        subtitle = if (row.status == HostStatusWord.NeedsYou) AnnotatedString(line, SpanStyle(TroupeTheme.colors.warning)) else line,
        icon = TroupeIcons.Monitor,
        chevron = true,
        onClick = onClick,
    )
}
