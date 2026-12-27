package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.troupeShadow

/** Copy for Settings › Computers (mockup `b-computers`). */
object ComputersCopy {
    const val TITLE = "Computers"
    const val BACK = "Back"
    const val IN_USE = "In use"
    const val ROUTE = "Route"
    const val LAST_SEEN = "Last seen"
    const val PAIRED = "Paired"
    const val RENAME = "Rename"
    const val REMOVE = "Remove"
    const val SAVE = "Save"
    const val CANCEL = "Cancel"
    const val NAME = "Computer name"
    const val ADD = "Add a computer"
    const val ARCHIVED = "Archived"
    const val ADVANCED = "Advanced"
    const val COPY_LOG = "Copy connection log"
    const val COPY_LOG_DETAIL = "Paste it into a bug report"
    const val COPIED = "Copied"
    const val EMPTY = "No computers yet. Add one to start."
    const val REMOVE_TITLE = "Remove {name}?"
    const val REMOVE_MESSAGE = "This phone forgets it. Your chats stay on {name}, and you can pair it again."

    fun fill(template: String, name: String): String = template.replace("{name}", name)
}

private val CardShape = RoundedCornerShape(16.dp)

/**
 * Settings › Computers (mockup `b-computers`): every saved computer as a card with its status word,
 * route, last seen and paired date, Rename and Remove; then Add a computer and the connection log.
 * Same state and events as the host picker ([HostPickerUiState], [HostPickerEvent]), so rename,
 * remove and the log share one reducer.
 */
@Composable
fun ComputersScreen(
    state: HostPickerUiState,
    onBack: () -> Unit,
    /** Choices of this phone for every computer, under the list. */
    thisPhone: @Composable () -> Unit = {},
    onEvent: (HostPickerEvent) -> Unit,
) {
    val colors = TroupeTheme.colors
    val insets = WindowInsets.safeDrawing.asPaddingValues()
    Box(Modifier.fillMaxSize().background(colors.background)) {
        Column(
            Modifier
                .fillMaxSize()
                .padding(
                    start = insets.calculateLeftPadding(LayoutDirection.Ltr),
                    end = insets.calculateRightPadding(LayoutDirection.Ltr),
                    top = insets.calculateTopPadding(),
                ),
        ) {
            Row(Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(
                    Modifier
                        .size(48.dp)
                        .clip(TroupeRadii.XlShape)
                        .clickable(role = Role.Button, onClick = onBack)
                        .semantics { contentDescription = ComputersCopy.BACK },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(TroupeIcons.ArrowLeft, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(22.dp))
                }
                Text(
                    ComputersCopy.TITLE,
                    style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium, fontSize = 16.sp),
                    color = colors.foreground,
                    modifier = Modifier.padding(start = 4.dp).semantics { heading() },
                )
            }
            Column(
                Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .padding(top = 4.dp, bottom = 24.dp + insets.calculateBottomPadding())
                    .widthIn(max = 640.dp),
            ) {
                state.error?.let { FormError(it, Modifier.padding(horizontal = 24.dp, vertical = 4.dp)) }
                if (state.hosts.isEmpty() && state.archived.isEmpty() && !state.loading) {
                    Text(
                        ComputersCopy.EMPTY,
                        style = TroupeTheme.typography.caption,
                        color = colors.mutedForeground,
                        modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
                    )
                }
                state.hosts.forEach { ComputerCard(it, state, onEvent) }
                Card {
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .heightIn(min = 56.dp)
                            .clickable(role = Role.Button) { onEvent(HostPickerEvent.AddHost) }
                            .padding(horizontal = 16.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        Icon(TroupeIcons.Plus, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(22.dp))
                        Text(ComputersCopy.ADD, style = TroupeTheme.typography.sheetRowTitle, color = colors.foreground)
                    }
                }
                if (state.archived.isNotEmpty()) {
                    Section(ComputersCopy.ARCHIVED)
                    state.archived.forEach { ComputerCard(it, state, onEvent) }
                }
                thisPhone()
                Section(ComputersCopy.ADVANCED)
                Card {
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .heightIn(min = 56.dp)
                            .clickable(role = Role.Button) { onEvent(HostPickerEvent.CopyConnectionLog) }
                            .padding(horizontal = 16.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        Icon(
                            if (state.logCopied) TroupeIcons.Check else TroupeIcons.Copy,
                            contentDescription = null,
                            tint = colors.mutedForeground,
                            modifier = Modifier.size(22.dp),
                        )
                        Column(Modifier.weight(1f)) {
                            Text(ComputersCopy.COPY_LOG, style = TroupeTheme.typography.sheetRowTitle, color = colors.foreground)
                            Text(
                                if (state.logCopied) ComputersCopy.COPIED else ComputersCopy.COPY_LOG_DETAIL,
                                style = TroupeTheme.typography.sheetRowSubtitle,
                                color = colors.mutedForeground,
                            )
                        }
                    }
                }
            }
        }

        SheetHost(state.removeTarget) { target ->
            TroupePhoneModal(
                visible = true,
                onDismissRequest = { onEvent(HostPickerEvent.DismissRemove) },
                title = ComputersCopy.fill(ComputersCopy.REMOVE_TITLE, target.name),
                message = state.removeError ?: ComputersCopy.fill(ComputersCopy.REMOVE_MESSAGE, target.name),
                confirmLabel = ComputersCopy.REMOVE,
                dismissLabel = ComputersCopy.CANCEL,
                destructive = true,
                onConfirm = { onEvent(HostPickerEvent.ConfirmRemove) },
            )
        }
    }
}

@Composable
private fun Section(title: String) {
    Text(
        title,
        style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium),
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier.padding(start = 24.dp, end = 24.dp, top = 14.dp, bottom = 6.dp).semantics { heading() },
    )
}

@Composable
private fun Card(content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier
            .padding(horizontal = 12.dp, vertical = 6.dp)
            .fillMaxWidth()
            .troupeShadow(TroupeTheme.shadows.control, CardShape, fill = TroupeTheme.colors.card)
            .clip(CardShape),
        content = content,
    )
}

/** `.b-pc`: one computer. Rename turns its name into a field inside the card. */
@Composable
private fun ComputerCard(row: HostRowUi, state: HostPickerUiState, onEvent: (HostPickerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val renaming = state.renamingId == row.id
    Card {
        Column(Modifier.padding(top = 4.dp, bottom = 14.dp)) {
            Row(
                Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(start = 14.dp, end = 14.dp, top = 10.dp, bottom = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Box(
                    Modifier
                        .size(34.dp)
                        .clip(TroupeRadii.XlShape)
                        .background(colors.secondary)
                        .border(TroupeHairline.Thin, colors.border, TroupeRadii.XlShape),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(TroupeIcons.Monitor, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(18.dp))
                }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(row.name, style = TroupeTheme.typography.sheetRowTitle.copy(fontWeight = FontWeight.Medium), color = colors.foreground, maxLines = 1)
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        StatusWord(HostsLogic.statusWord(row.status), HostsLogic.lamp(row.status))
                        statusTail(row)?.let {
                            Text("·", style = TroupeTheme.typography.caption, color = colors.mutedForeground)
                            Text(it, style = TroupeTheme.typography.caption, color = colors.mutedForeground, maxLines = 1)
                        }
                    }
                }
                if (row.isActive) Tag(ComputersCopy.IN_USE)
            }
            Column(Modifier.padding(start = 60.dp, end = 16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                row.routeDetail?.let { Detail(ComputersCopy.ROUTE, it) }
                row.lastSeenDetail?.let { Detail(ComputersCopy.LAST_SEEN, it) }
                row.pairedLabel?.let { Detail(ComputersCopy.PAIRED, it) }
            }
            if (renaming) {
                Column(Modifier.padding(start = 14.dp, end = 14.dp, top = 14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    HostsTextField(
                        value = state.renameValue,
                        onValueChange = { onEvent(HostPickerEvent.RenameValueChange(it)) },
                        label = ComputersCopy.NAME,
                        onSubmit = { onEvent(HostPickerEvent.SaveRename) },
                    )
                    state.renameError?.let { FormError(it) }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Spacer(Modifier.weight(1f))
                        TroupeButton(text = ComputersCopy.CANCEL, onClick = { onEvent(HostPickerEvent.CancelRename) }, variant = TroupeButtonVariant.Ghost)
                        TroupeButton(text = ComputersCopy.SAVE, onClick = { onEvent(HostPickerEvent.SaveRename) }, variant = TroupeButtonVariant.Secondary)
                    }
                }
            } else {
                Row(Modifier.fillMaxWidth().padding(start = 14.dp, end = 14.dp, top = 14.dp)) {
                    CardButton(ComputersCopy.RENAME, TroupeIcons.Edit, "${ComputersCopy.RENAME} ${row.name}") { onEvent(HostPickerEvent.StartRename(row.id)) }
                    Spacer(Modifier.weight(1f))
                    CardButton(ComputersCopy.REMOVE, TroupeIcons.Trash2, "${ComputersCopy.REMOVE} ${row.name}", destructive = true) {
                        onEvent(HostPickerEvent.RequestRemove(row.id))
                    }
                }
            }
        }
    }
}

/** After the status word: how the phone reaches it when online, else when it was last seen, else why not. */
private fun statusTail(row: HostRowUi): String? = when {
    row.statusDetail != null -> row.statusDetail
    row.status == HostStatusWord.Online -> row.routeLabel?.let { "via $it" }
    row.status == HostStatusWord.Offline -> row.lastSeenLabel?.let { "last seen $it" }
    else -> null
}

@Composable
private fun Detail(key: String, value: String) {
    Row {
        Text(key, style = TroupeTheme.typography.caption, color = TroupeTheme.colors.mutedForeground, modifier = Modifier.width(88.dp))
        Text(value, style = TroupeTheme.typography.caption, color = TroupeTheme.colors.foreground.copy(alpha = 0.8f))
    }
}

/** `.btn`: a 48dp raised button; Remove keeps the control fill and takes the destructive colour. */
@Composable
private fun CardButton(text: String, icon: ImageVector, description: String, destructive: Boolean = false, onClick: () -> Unit) {
    TroupeButton(
        onClick = onClick,
        variant = TroupeButtonVariant.Secondary,
        size = TroupeButtonSize.Touch,
        modifier = Modifier.heightIn(min = 48.dp).semantics(mergeDescendants = true) { contentDescription = description },
    ) {
        val tint = if (destructive) TroupeTheme.colors.destructive else LocalContentColor.current
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(18.dp))
        Text(text, style = TroupeTheme.typography.button, color = tint)
    }
}
