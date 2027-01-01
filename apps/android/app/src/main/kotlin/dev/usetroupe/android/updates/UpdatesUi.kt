package dev.usetroupe.android.updates

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.sheet.RowWords
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow
import dev.usetroupe.android.feature.chat.composer.ComposerNote
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first

/** The updates of this app on Settings. Draws nothing in a build that has none. */
@Composable
internal fun UpdatesSection(updates: AppUpdates = LocalAppUpdates.current) {
    val state by updates.state.collectAsStateWithLifecycle()
    val context = LocalContext.current
    state?.let { UpdateRows(it, updates::setAutomatic) { updates.goOn(it.update, context) } }
}

@Composable
internal fun UpdateRows(state: UpdatesState, onAutomatic: (Boolean) -> Unit, onGoOn: () -> Unit) {
    SectionLabel(UpdatesCopy.SECTION, top = 20.dp)
    SheetSwitchRow(UpdatesCopy.AUTOMATIC, state.automatic, onAutomatic, subtitle = UpdatesCopy.AUTOMATIC_DETAIL, icon = TroupeIcons.RefreshCw)
    val words = UpdatesCopy.of(state.update)
    val all = UpdatesCopy.all(state.update.version ?: NewVersion(code = 1000, bytes = 1))
    SheetRow(
        words.title,
        modifier = Modifier.semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
        subtitle = words.detail,
        icon = TroupeIcons.Download,
        action = { StateButton(words, all.mapTo(HashSet()) { it.button }, onGoOn) },
        turnsInto = all.map { RowWords(it.title, it.detail) },
    )
}

/** As wide as the widest of [all], so the words beside it keep their lines. */
@Composable
private fun StateButton(words: UpdateWords, all: Set<String>, onGoOn: () -> Unit) {
    val button = @Composable { label: String, modifier: Modifier, enabled: Boolean ->
        TroupeButton(label, onGoOn, modifier, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.PhoneSmall, enabled = enabled)
    }
    Box {
        all.forEach { button(it, Modifier.alpha(0f).clearAndSetSemantics {}, false) }
        button(words.button, Modifier.matchParentSize(), words.enabled)
    }
}

/**
 * The line over Home's composer about an update that waits for the person, or null. Only one that was known
 * as Home opened: one that is found later would lift the composer while it is being used.
 */
@Composable
internal fun updateNote(updates: AppUpdates = LocalAppUpdates.current): (@Composable ColumnScope.() -> Unit)? {
    val state by updates.state.collectAsStateWithLifecycle()
    var opened by remember(updates) { mutableStateOf(updates.state.value?.note?.version) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(updates, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { opened = updates.state.filterNotNull().first().note?.version }
    }
    val update = state?.note?.takeIf { it.version == opened } ?: return null
    return { UpdateNote(update, updates) }
}

@Composable
private fun UpdateNote(update: Update, updates: AppUpdates) {
    val context = LocalContext.current
    val words = UpdatesCopy.onHome(update)
    ComposerNote(
        words.title,
        words.detail,
        action = words.button,
        onAction = { updates.goOn(update, context) },
        onPutAway = { update.version?.let(updates::putAway) },
        putAwayLabel = UpdatesCopy.PUT_AWAY,
    )
}

private fun AppUpdates.goOn(update: Update, context: Context) {
    if (update is Update.NeedsPermission) context.openInstallPermission() else proceed()
}

/** Android's own page where a person lets this app install apps. */
private fun Context.openInstallPermission() {
    try {
        startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, "package:$packageName".toUri()))
    } catch (_: ActivityNotFoundException) {
        // A phone whose maker took the page away.
    }
}
