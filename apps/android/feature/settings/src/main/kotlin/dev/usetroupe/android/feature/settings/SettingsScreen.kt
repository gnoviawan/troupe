package dev.usetroupe.android.feature.settings

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.troupeShadow

/**
 * Settings (mockup `b-settings`): one scrolling page of grouped cards under a back bar. Account,
 * Computers, Project, Appearance, Notifications, Advanced, About, and Logs and bug reports.
 */
@Composable
fun SettingsScreen(state: SettingsUiState, onEvent: (SettingsEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val insets = WindowInsets.safeDrawing.asPaddingValues()
    var confirmingSignOut by rememberSaveable { mutableStateOf(false) }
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
            SettingsTopBar(SettingsCopy.TITLE, onBack = { onEvent(SettingsEvent.Back) })
            Column(
                Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .padding(bottom = 24.dp + insets.calculateBottomPadding())
                    .widthIn(max = 640.dp),
            ) {
                Section(SettingsCopy.ACCOUNT, first = true)
                Group { AccountRow(state, onSignOut = { confirmingSignOut = true }) }

                Section(SettingsCopy.COMPUTERS)
                Group {
                    if (state.computers.isEmpty()) {
                        ActionRow(SettingsCopy.MANAGE_COMPUTERS, value = SettingsCopy.NO_COMPUTERS, chevron = true) {
                            onEvent(SettingsEvent.OpenComputers)
                        }
                    }
                    state.computers.forEachIndexed { index, computer ->
                        if (index > 0) Hair(inset = 52.dp)
                        ComputerRow(computer) { onEvent(SettingsEvent.OpenComputers) }
                    }
                }

                state.project?.let { project ->
                    Section(SettingsCopy.PROJECT)
                    Group { ProjectRows(project, state.projectRename, onEvent) }
                }

                Section(SettingsCopy.APPEARANCE)
                Group(padding = 6.dp) { ThemeSegments(state.theme) { onEvent(SettingsEvent.SetTheme(it)) } }

                state.dictationLanguage?.let { language ->
                    Section(SettingsCopy.DICTATION)
                    Group { ActionRow(SettingsCopy.DICTATION_LANGUAGE, value = language, chevron = true) { onEvent(SettingsEvent.OpenDictationLanguage) } }
                }

                state.cards?.let { on ->
                    Section(SettingsCopy.CHATS)
                    Group { SwitchRow(SettingsCopy.CARDS, SettingsCopy.CARDS_DETAIL, checked = on, onChange = { onEvent(SettingsEvent.SetCards(it)) }) }
                    Note(if (state.cardsNotSaved) SettingsCopy.CARDS_NOT_SAVED else SettingsCopy.CARDS_NOTE)
                }

                Section(SettingsCopy.NOTIFICATIONS)
                Group {
                    SwitchRow(SettingsCopy.NOTIFY_NEEDS_YOU, checked = false, enabled = false) {}
                    Hair(inset = 16.dp)
                    SwitchRow(SettingsCopy.NOTIFY_FINISHED, checked = false, enabled = false) {}
                }
                Note(SettingsCopy.NOTIFICATIONS_OFF)

                Section(SettingsCopy.ADVANCED)
                Group {
                    SwitchRow(
                        title = SettingsCopy.ALLOW_CLEARTEXT,
                        detail = SettingsCopy.ALLOW_CLEARTEXT_DETAIL,
                        checked = state.allowCleartextDirect,
                        onChange = { onEvent(SettingsEvent.AllowCleartextDirect(it)) },
                    )
                }

                Section(SettingsCopy.ABOUT)
                Group {
                    ActionRow(
                        title = SettingsCopy.fill(SettingsCopy.VERSION_ROW, "version", state.version),
                        value = state.build.takeIf { it.isNotEmpty() }?.let { SettingsCopy.fill(SettingsCopy.BUILD_ROW, "build", it) },
                    )
                    Hair(inset = 16.dp)
                    ActionRow(SettingsCopy.REPORT_BUG, trailingIcon = TroupeIcons.ExternalLink) { onEvent(SettingsEvent.OpenBugReport) }
                }

                Section(SettingsCopy.LOGS)
                Group {
                    ActionRow(
                        title = SettingsCopy.COPY_CONNECTION_LOG,
                        detail = SettingsCopy.COPY_CONNECTION_LOG_DETAIL,
                        leadingIcon = if (state.logCopied) TroupeIcons.Check else TroupeIcons.Copy,
                        value = if (state.logCopied) SettingsCopy.COPIED else null,
                    ) { onEvent(SettingsEvent.CopyConnectionLog) }
                }
            }
        }

        SheetHost(state.bugReport) { ReportBugSheet(it, onEvent) }
        TroupePhoneModal(
            visible = confirmingSignOut,
            onDismissRequest = { confirmingSignOut = false },
            title = SettingsCopy.SIGN_OUT_CONFIRM_TITLE,
            message = SettingsCopy.SIGN_OUT_CONFIRM_MESSAGE,
            confirmLabel = SettingsCopy.SIGN_OUT,
            dismissLabel = SettingsCopy.CANCEL,
            destructive = true,
            onConfirm = {
                confirmingSignOut = false
                onEvent(SettingsEvent.SignOut)
            },
        )
    }
}

/** `.ab`: a 44dp back target (48dp hit area) and the 16/22 medium title. */
@Composable
fun SettingsTopBar(title: String, onBack: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(
            Modifier
                .size(48.dp)
                .clip(TroupeRadii.XlShape)
                .clickable(role = Role.Button, onClick = onBack)
                .semantics { contentDescription = SettingsCopy.BACK },
            contentAlignment = Alignment.Center,
        ) {
            Icon(TroupeIcons.ArrowLeft, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(22.dp))
        }
        Text(
            title,
            style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium, fontSize = 16.sp),
            color = colors.foreground,
            modifier = Modifier.padding(start = 4.dp).semantics { heading() },
        )
    }
}

/** `.b-sec`: 13/18 medium muted, inset 24dp. */
@Composable
private fun Section(title: String, first: Boolean = false) {
    Text(
        title,
        style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium),
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier.padding(start = 24.dp, end = 24.dp, top = if (first) 4.dp else 14.dp, bottom = 6.dp).semantics { heading() },
    )
}

private val GroupShape = RoundedCornerShape(16.dp)

/** `.b-grp`: a 16dp-radius card, 12dp from the screen edges. */
@Composable
private fun Group(padding: Dp = 0.dp, content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier
            .padding(horizontal = 12.dp)
            .fillMaxWidth()
            .troupeShadow(TroupeTheme.shadows.control, GroupShape, fill = TroupeTheme.colors.card)
            .clip(GroupShape)
            .padding(padding),
        content = content,
    )
}

@Composable
private fun Note(text: String) {
    Text(
        text,
        style = TroupeTheme.typography.caption,
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier.padding(start = 24.dp, end = 24.dp, top = 6.dp),
    )
}

@Composable
private fun Hair(inset: Dp) {
    Box(Modifier.padding(start = inset).fillMaxWidth().height(TroupeHairline.Thin).background(TroupeTheme.colors.border))
}

/** `.b-act`: a 52dp row, optional leading icon, title, then the muted value and a chevron or icon. */
@Composable
private fun ActionRow(
    title: String,
    detail: String? = null,
    leadingIcon: ImageVector? = null,
    value: String? = null,
    chevron: Boolean = false,
    trailingIcon: ImageVector? = null,
    trailing: (@Composable RowScope.() -> Unit)? = null,
    onClick: (() -> Unit)? = null,
) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        if (leadingIcon != null) Icon(leadingIcon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(22.dp))
        Column(Modifier.weight(1f)) {
            Text(title, style = TroupeTheme.typography.sheetRowTitle, color = colors.foreground)
            if (detail != null) Text(detail, style = TroupeTheme.typography.sheetRowSubtitle, color = colors.mutedForeground)
        }
        trailing?.invoke(this)
        if (value != null) Text(value, style = TroupeTheme.typography.caption, color = colors.mutedForeground, maxLines = 1)
        if (chevron) Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
        if (trailingIcon != null) Icon(trailingIcon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
    }
}

@Composable
private fun AccountRow(state: SettingsUiState, onSignOut: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (state.signedIn) {
            Box(
                Modifier.size(36.dp).background(colors.secondary, CircleShape).border(TroupeHairline.Thin, colors.border, CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                Text(state.initials, style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.SemiBold), color = colors.foreground)
            }
        }
        Column(Modifier.weight(1f)) {
            Text(
                if (state.signedIn) state.connectLogin ?: state.initials else SettingsCopy.NOT_SIGNED_IN,
                style = TroupeTheme.typography.sheetRowTitle.copy(fontWeight = FontWeight.Medium),
                color = colors.foreground,
            )
            Text(
                if (state.signedIn) SettingsCopy.SIGNED_IN else SettingsCopy.NOT_SIGNED_IN_DETAIL,
                style = TroupeTheme.typography.sheetRowSubtitle,
                color = colors.mutedForeground,
            )
        }
        TroupeButton(
            text = SettingsCopy.SIGN_OUT,
            onClick = onSignOut,
            variant = TroupeButtonVariant.Secondary,
            size = TroupeButtonSize.Touch,
            enabled = !state.signingOut,
        )
    }
}

@Composable
private fun ComputerRow(computer: SettingsComputer, onClick: () -> Unit) {
    ActionRow(
        title = computer.name,
        leadingIcon = TroupeIcons.Monitor,
        chevron = true,
        trailing = { StatusWord(computer.status) },
        onClick = onClick,
    )
}

/** `.word`: a 6dp dot and the word. Online is the connection colour, needs you the warning colour. */
@Composable
fun StatusWord(status: ComputerStatus, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val dot = when (status) {
        ComputerStatus.Online -> colors.connection
        ComputerStatus.NeedsYou -> colors.warning
        ComputerStatus.Connecting, ComputerStatus.Offline -> colors.mutedForeground.copy(alpha = 0.6f)
    }
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Box(Modifier.size(6.dp).background(dot, CircleShape))
        Text(status.word, style = TroupeTheme.typography.caption, color = colors.mutedForeground, maxLines = 1)
    }
}

@Composable
private fun ProjectRows(project: SettingsProject, rename: ProjectRename?, onEvent: (SettingsEvent) -> Unit) {
    if (rename == null) {
        ActionRow(
            title = SettingsCopy.PROJECT_NAME,
            detail = project.name,
            trailing = {
                TroupeButton(
                    text = SettingsCopy.RENAME,
                    onClick = { onEvent(SettingsEvent.StartProjectRename) },
                    variant = TroupeButtonVariant.Secondary,
                    size = TroupeButtonSize.Sm,
                    modifier = Modifier.semantics { contentDescription = SettingsCopy.RENAME_PROJECT },
                )
            },
        )
    } else {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            SettingsField(
                value = rename.value,
                onValueChange = { onEvent(SettingsEvent.ProjectNameChange(it)) },
                label = SettingsCopy.PROJECT_NAME,
                enabled = !rename.saving,
                onSubmit = { onEvent(SettingsEvent.SaveProjectRename) },
            )
            rename.error?.let { Text(it, style = TroupeTheme.typography.caption, color = TroupeTheme.colors.destructive) }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Spacer(Modifier.weight(1f))
                TroupeButton(
                    text = SettingsCopy.CANCEL,
                    onClick = { onEvent(SettingsEvent.CancelProjectRename) },
                    variant = TroupeButtonVariant.Ghost,
                    size = TroupeButtonSize.Touch,
                )
                TroupeButton(
                    text = SettingsCopy.SAVE,
                    onClick = { onEvent(SettingsEvent.SaveProjectRename) },
                    variant = TroupeButtonVariant.Secondary,
                    size = TroupeButtonSize.Touch,
                    enabled = !rename.saving,
                )
            }
        }
    }
    project.path?.let { path ->
        Hair(inset = 16.dp)
        ActionRow(title = SettingsCopy.PROJECT_FOLDER, detail = path)
    }
}

/**
 * Theme as a three-way segmented track. The picked one takes a 10% foreground fill and nothing
 * else (no tick, no colour), the DS pick-one rule.
 */
@Composable
private fun ThemeSegments(selected: ThemeChoice, onSelect: (ThemeChoice) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .clip(TroupeRadii.XlShape)
            .background(colors.muted)
            .padding(4.dp)
            .selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        ThemeChoice.entries.forEach { choice ->
            val active = choice == selected
            Row(
                Modifier
                    .weight(1f)
                    .heightIn(min = 44.dp)
                    .clip(RoundedCornerShape(9.dp))
                    .background(colors.foreground.copy(alpha = if (active) 0.10f else 0f))
                    .selectable(selected = active, role = Role.RadioButton, onClick = { onSelect(choice) }),
                horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (choice == ThemeChoice.System) {
                    Icon(
                        TroupeIcons.Smartphone,
                        contentDescription = null,
                        tint = if (active) colors.foreground else colors.mutedForeground,
                        modifier = Modifier.size(16.dp),
                    )
                }
                Text(
                    choice.label,
                    style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium, fontSize = 14.sp),
                    color = if (active) colors.foreground else colors.mutedForeground,
                )
            }
        }
    }
}

/** A row whose whole surface toggles its switch; screen readers hear one switch. */
@Composable
private fun SwitchRow(
    title: String,
    detail: String? = null,
    checked: Boolean,
    enabled: Boolean = true,
    onChange: (Boolean) -> Unit,
) {
    Box(
        Modifier
            .alpha(if (enabled) 1f else 0.5f)
            .clickable(enabled = enabled, role = Role.Switch) { onChange(!checked) }
            .semantics(mergeDescendants = true) {
                role = Role.Switch
                toggleableState = ToggleableState(checked)
                stateDescription = if (checked) "On" else "Off"
                if (!enabled) disabled()
            },
    ) {
        ActionRow(title = title, detail = detail, trailing = { SettingsSwitch(checked, Modifier.clearAndSetSemantics {}) })
    }
}

/** `.sw`: a 44x26 track and a 20dp thumb. */
@Composable
private fun SettingsSwitch(checked: Boolean, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val x by animateDpAsState(
        if (checked) 21.dp else 3.dp,
        tween(if (TroupeTheme.reducedMotion) 0 else TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "switch-thumb",
    )
    Box(modifier.size(44.dp, 26.dp).background(if (checked) colors.switchTrackOn else colors.switchTrackOff, TroupeRadii.Full)) {
        Box(
            Modifier
                .offset(x = x, y = 3.dp)
                .size(20.dp)
                .troupeShadow(TroupeTheme.shadows.control, TroupeRadii.Full, fill = if (checked) colors.switchThumbOn else colors.switchThumbOff),
        )
    }
}

/** `Input` on a coarse pointer: 44dp, 8dp radius, 1dp field border, 16/24 text. */
@Composable
private fun SettingsField(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    placeholder: String? = null,
    enabled: Boolean = true,
    singleLine: Boolean = true,
    onSubmit: (() -> Unit)? = null,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    BasicTextField(
        value = value,
        onValueChange = onValueChange,
        enabled = enabled,
        singleLine = singleLine,
        minLines = if (singleLine) 1 else 4,
        textStyle = type.field.copy(color = colors.foreground),
        cursorBrush = SolidColor(colors.foreground),
        keyboardOptions = KeyboardOptions(
            capitalization = KeyboardCapitalization.Sentences,
            imeAction = if (singleLine) ImeAction.Done else ImeAction.Default,
        ),
        keyboardActions = KeyboardActions(onDone = { onSubmit?.invoke() }),
        modifier = Modifier.fillMaxWidth().semantics { contentDescription = label },
        decorationBox = { inner ->
            Box(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = 44.dp)
                    .clip(TroupeRadii.LgShape)
                    .background(colors.background)
                    .border(TroupeHairline.Regular, colors.fieldBorder, TroupeRadii.LgShape)
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                contentAlignment = Alignment.TopStart,
            ) {
                if (value.isEmpty() && placeholder != null) Text(placeholder, style = type.field, color = colors.mutedForeground)
                inner()
            }
        },
    )
}

@Composable
private fun ReportBugSheet(report: BugReportUi, onEvent: (SettingsEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(SettingsEvent.CloseBugReport) },
        title = SettingsCopy.BUG_TITLE,
    ) {
        val colors = TroupeTheme.colors
        when (val stage = report.stage) {
            is BugReportStage.Filed -> {
                Outcome(SettingsCopy.BUG_FILED, SettingsCopy.BUG_FILED_DETAIL)
                TroupeButton(
                    text = SettingsCopy.BUG_OPEN_ISSUE,
                    onClick = { onEvent(SettingsEvent.OpenFiledIssue) },
                    leadingIcon = TroupeIcons.ExternalLink,
                    modifier = Modifier.fillMaxWidth(),
                )
                TroupeButton(
                    text = SettingsCopy.DONE,
                    onClick = { onEvent(SettingsEvent.CloseBugReport) },
                    variant = TroupeButtonVariant.Ghost,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            is BugReportStage.CopiedInstead -> {
                Outcome(SettingsCopy.BUG_COPIED, stage.reason?.let { "${SettingsCopy.BUG_COPIED_DETAIL} ($it)" } ?: SettingsCopy.BUG_COPIED_DETAIL)
                TroupeButton(
                    text = SettingsCopy.DONE,
                    onClick = { onEvent(SettingsEvent.CloseBugReport) },
                    variant = TroupeButtonVariant.Secondary,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            BugReportStage.Editing, BugReportStage.Sending -> {
                val sending = stage == BugReportStage.Sending
                Text(SettingsCopy.BUG_TITLE_FIELD, style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium), color = colors.foreground)
                SettingsField(
                    value = report.title,
                    onValueChange = { onEvent(SettingsEvent.BugTitleChange(it)) },
                    label = SettingsCopy.BUG_TITLE_FIELD,
                    placeholder = SettingsCopy.BUG_TITLE_HINT,
                    enabled = !sending,
                )
                Text(SettingsCopy.BUG_DESCRIPTION_FIELD, style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium), color = colors.foreground)
                SettingsField(
                    value = report.description,
                    onValueChange = { onEvent(SettingsEvent.BugDescriptionChange(it)) },
                    label = SettingsCopy.BUG_DESCRIPTION_FIELD,
                    placeholder = SettingsCopy.BUG_DESCRIPTION_HINT,
                    enabled = !sending,
                    singleLine = false,
                )
                report.error?.let { Text(it, style = TroupeTheme.typography.caption, color = colors.destructive) }
                Text(SettingsCopy.BUG_NOTE, style = TroupeTheme.typography.caption, color = colors.mutedForeground)
                TroupeButton(
                    text = if (sending) SettingsCopy.BUG_SENDING else SettingsCopy.BUG_SEND,
                    onClick = { onEvent(SettingsEvent.SubmitBugReport) },
                    enabled = !sending,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
    }
}

@Composable
private fun Outcome(title: String, detail: String) {
    Column(Modifier.padding(horizontal = 4.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(title, style = TroupeTheme.typography.sheetRowTitle.copy(fontWeight = FontWeight.Medium), color = TroupeTheme.colors.foreground)
        Text(detail, style = TroupeTheme.typography.caption, color = TroupeTheme.colors.mutedForeground)
    }
}
