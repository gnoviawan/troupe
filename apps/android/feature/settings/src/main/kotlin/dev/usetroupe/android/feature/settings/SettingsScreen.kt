package dev.usetroupe.android.feature.settings

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.PhoneIcons
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.SectionLink
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * Settings, one page: who you are, then the computer with its name on top, then this phone, then help.
 *
 * @param rows the rows that open a page, with what stands at their end; a link that is not in it has no row
 * @param updates a section of its own in a build that updates itself
 */
@Composable
fun SettingsScreen(state: SettingsUiState, rows: Map<SettingsLink, SettingsRow>, updates: @Composable () -> Unit = {}, onEvent: (SettingsEvent) -> Unit) {
    var choosingTheme by rememberSaveable { mutableStateOf(false) }
    Box(Modifier.fillMaxSize()) {
        SettingsPageFrame(SettingsCopy.TITLE, onBack = { onEvent(SettingsEvent.Back) }) {
            AccountRow(state) { onEvent(SettingsEvent.OpenAccount) }

            val computer = state.computer
            if (computer != null) {
                SectionLink(
                    computer.name,
                    { onEvent(SettingsEvent.OpenComputers) },
                    lamp = lampColor(computer.status),
                    state = computer.status.word,
                    showState = computer.status != ComputerStatus.Online,
                    action = SettingsCopy.MANAGE_COMPUTERS,
                )
                WatchOnlyCard(computer.watch) { onEvent(SettingsEvent.AskForAccess) }
                LinkRows(rows, onThisPhone = false, onEvent)
                CardsRow(state, computer, onEvent)
            } else {
                SectionLabel(SettingsCopy.COMPUTERS, top = 20.dp)
                SheetRow(
                    SettingsCopy.MANAGE_COMPUTERS,
                    icon = TroupeIcons.Monitor,
                    value = SettingsCopy.NO_COMPUTERS.takeUnless { state.hasComputers },
                    chevron = true,
                    onClick = { onEvent(SettingsEvent.OpenComputers) },
                )
                AllowPlainLanRow(state.allowCleartextDirect, { onEvent(SettingsEvent.AllowCleartextDirect(it)) }, icon = TroupeIcons.Wifi)
            }

            SectionLabel(SettingsCopy.THIS_PHONE, top = 20.dp)
            LinkRows(rows, onThisPhone = true, onEvent)
            SheetRow(SettingsCopy.APPEARANCE, icon = TroupeIcons.Palette, value = state.theme.label, chevron = true, onClick = { choosingTheme = true })
            state.dictationLanguage?.let { language ->
                SheetRow(
                    SettingsCopy.DICTATION,
                    icon = PhoneIcons.Mic,
                    value = language,
                    chevron = true,
                    onClick = { onEvent(SettingsEvent.OpenDictationLanguage) },
                )
            }

            updates()

            SectionLabel(SettingsCopy.HELP, top = 20.dp)
            SheetRow(SettingsCopy.REPORT_BUG, icon = TroupeIcons.Bug, chevron = true, onClick = { onEvent(SettingsEvent.OpenBugReport) })
            SheetRow(SettingsCopy.ABOUT, icon = TroupeIcons.Info, value = state.version, chevron = true, onClick = { onEvent(SettingsEvent.OpenAbout) })
        }

        SheetHost(state.bugReport) { ReportBugSheet(it, onEvent) }
        AppearanceSheet(choosingTheme, state.theme, onDismiss = { choosingTheme = false }) {
            choosingTheme = false
            onEvent(SettingsEvent.SetTheme(it))
        }
    }
}

@Composable
private fun AccountRow(state: SettingsUiState, onOpen: () -> Unit) {
    SheetRow(
        state.accountName,
        subtitle = if (state.signedIn) SettingsCopy.SIGNED_IN else SettingsCopy.NOT_SIGNED_IN_DETAIL,
        leading = if (state.signedIn) ({ PersonMark(state.initials) }) else null,
        chevron = state.canSignOut,
        onClick = onOpen.takeIf { state.canSignOut },
    )
}

internal val SettingsUiState.accountName: String
    get() = if (signedIn) connectLogin ?: initials else SettingsCopy.NOT_SIGNED_IN

@Composable
private fun LinkRows(rows: Map<SettingsLink, SettingsRow>, onThisPhone: Boolean, onEvent: (SettingsEvent) -> Unit) {
    val warning = TroupeTheme.colors.warning
    SettingsLink.entries.forEach { link ->
        val row = rows[link]
        if (row != null && link.onThisPhone == onThisPhone) {
            // Large text puts the value on a line of its own. It is kept until the value is known, but not
            // for the agents, which mostly have nothing to say.
            val value = row.value?.let { text ->
                if (row.needsYou) buildAnnotatedString { withStyle(SpanStyle(color = warning)) { append(text) } } else text
            } ?: " ".takeUnless { row.known || link == SettingsLink.Agents }
            SheetRow(link.title, icon = link.icon, value = value, chevron = true, onClick = { onEvent(SettingsEvent.Open(link)) })
        }
    }
}

/** No switch until the computer has said how it is set: off would be a guess. */
@Composable
private fun CardsRow(state: SettingsUiState, computer: SettingsComputer, onEvent: (SettingsEvent) -> Unit) {
    val on = state.cards
    if (on == null) {
        SheetRow(SettingsCopy.CARDS, subtitle = SettingsCopy.CARDS_DETAIL, icon = TroupeIcons.Canvas)
    } else {
        SheetSwitchRow(
            SettingsCopy.CARDS,
            on,
            { onEvent(SettingsEvent.SetCards(it)) },
            subtitle = if (state.cardsNotSaved) SettingsCopy.CARDS_NOT_SAVED else SettingsCopy.CARDS_DETAIL,
            icon = TroupeIcons.Canvas,
            enabled = computer.canChange,
        )
    }
}

@Composable
private fun AppearanceSheet(visible: Boolean, current: ThemeChoice, onDismiss: () -> Unit, onPick: (ThemeChoice) -> Unit) {
    TroupeMobileSheet(visible, onDismiss, SettingsCopy.APPEARANCE, bodyPadding = PaddingValues(0.dp), bodySpacing = 0.dp) {
        ThemeChoice.entries.forEach { choice ->
            SheetRow(
                choice.label,
                subtitle = SettingsCopy.APPEARANCE_SYSTEM_DETAIL.takeIf { choice == ThemeChoice.System },
                selected = choice == current,
                onClick = { onPick(choice) },
            )
        }
    }
}
