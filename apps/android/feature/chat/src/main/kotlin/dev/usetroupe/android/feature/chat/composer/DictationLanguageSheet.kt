package dev.usetroupe.android.feature.chat.composer

import android.view.WindowManager
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSearchField
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import kotlinx.coroutines.delay

private const val MORE_LANGUAGES = "More languages"

/** Settings' way to the same choice: the sheet, with nothing listening. */
@Composable
fun DictationLanguageSetting(visible: Boolean, onDismiss: () -> Unit) =
    DictationLanguageSheet(rememberVoiceInput(), visible, onDismiss)

/**
 * The dictation language: the phone's own languages first, their offline packs, then every other
 * language the recognizer reports behind More languages. It opens in its own window, because the
 * dictation row sits at the bottom of a layout and a sheet covers the screen.
 */
@Composable
internal fun DictationLanguageSheet(voice: VoiceInput, visible: Boolean, onDismiss: () -> Unit) {
    var open by remember { mutableStateOf(false) }
    LaunchedEffect(visible) {
        if (visible) {
            voice.showLanguages()
            open = true
        } else if (open) {
            // The sheet slides out before its window goes.
            delay(TroupeDurations.SHEET_CLOSE.toLong())
            open = false
        }
    }
    if (!open) return
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val window = (LocalView.current.parent as? DialogWindowProvider)?.window
        SideEffect {
            // The sheet draws its own scrim.
            window?.setDimAmount(0f)
            // Before Android 11 a window hears about the keyboard only in this mode.
            @Suppress("DEPRECATION")
            window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        }
        // The chat's own keyboard padding stops at its window, so the search field lifts the sheet here.
        DictationLanguageSheetContent(voice, visible, onDismiss, Modifier.imePadding())
    }
}

@Composable
internal fun DictationLanguageSheetContent(
    voice: VoiceInput,
    visible: Boolean,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    initiallyAll: Boolean = false,
) {
    val languages = voice.languages
    var all by rememberSaveable { mutableStateOf(initiallyAll) }
    var query by rememberSaveable { mutableStateOf("") }
    val pick: (String) -> Unit = {
        voice.pick(it)
        onDismiss()
    }
    TroupeMobileSheet(
        visible = visible,
        onDismissRequest = onDismiss,
        modifier = modifier,
        title = if (all) MORE_LANGUAGES else "Dictation language",
        path = if (all) listOf(MORE_LANGUAGES) else emptyList(),
        onBack = { all = false },
        bodySpacing = 0.dp,
    ) { route ->
        if (route == null) OwnLanguages(languages, pick, voice::download, onMore = { all = true }) else OtherLanguages(languages, query, { query = it }, pick)
    }
}

@Composable
private fun OwnLanguages(languages: VoiceLanguages, onPick: (String) -> Unit, onDownload: (String) -> Unit, onMore: () -> Unit) {
    SheetGroup {
        languages.spoken.forEach { LanguageRow(it, selected = it == languages.current, onPick) }
        if (languages.others.isNotEmpty()) {
            SheetRow(MORE_LANGUAGES, value = languages.others.size.toString(), chevron = true, onClick = onMore, modifier = Modifier.testTag("voice-more-languages"))
        }
    }
    if (languages.mixed.isNotEmpty()) {
        val names = (listOf(languages.current) + languages.mixed).map(::languageName)
        Text(
            "You can mix ${names.dropLast(1).joinToString(", ")} and ${names.last()} in one sentence.",
            style = TroupeTheme.typography.sheetRowSubtitle,
            color = TroupeTheme.colors.mutedForeground,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 10.dp),
        )
    }
    if (languages.downloadable.isNotEmpty()) {
        SheetGroup(label = "Offline") {
            languages.downloadable.forEach { tag ->
                val state = languages.download?.takeIf { it.language == tag }?.state
                SheetRow(
                    title = "Download ${languageName(tag)}",
                    subtitle = when (state) {
                        is DownloadState.Running -> "Downloading, ${state.percent}%"
                        DownloadState.Scheduled -> "Your phone downloads it in the background"
                        DownloadState.Failed -> "Did not download. Tap to try again"
                        DownloadState.Done, null -> "Dictate without a network"
                    },
                    icon = TroupeIcons.Download,
                    enabled = state !is DownloadState.Running && state != DownloadState.Scheduled,
                    onClick = { onDownload(tag) },
                    modifier = Modifier.testTag("voice-download-$tag"),
                )
            }
        }
    }
}

@Composable
private fun OtherLanguages(languages: VoiceLanguages, query: String, onQuery: (String) -> Unit, onPick: (String) -> Unit) {
    SheetSearchField(query, onQuery, placeholder = "Search languages", label = "Search languages", modifier = Modifier.padding(bottom = 8.dp))
    val shown = languages.others.filter { tag -> listOfNotNull(languageName(tag), regionName(tag), tag).any { it.contains(query.trim(), ignoreCase = true) } }
    if (shown.isEmpty()) {
        Text(
            "No languages match.",
            style = TroupeTheme.typography.row,
            color = TroupeTheme.colors.mutedForeground,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 14.dp),
        )
        return
    }
    SheetGroup { shown.forEach { LanguageRow(it, selected = false, onPick) } }
}

@Composable
private fun LanguageRow(tag: String, selected: Boolean, onPick: (String) -> Unit) =
    SheetRow(languageName(tag), subtitle = regionName(tag), selected = selected, onClick = { onPick(tag) }, modifier = Modifier.testTag("voice-language-$tag"))
