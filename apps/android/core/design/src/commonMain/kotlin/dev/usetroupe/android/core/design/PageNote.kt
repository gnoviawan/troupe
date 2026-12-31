package dev.usetroupe.android.core.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

/**
 * A page or tab with nothing to show, or that could not read it: one sentence in the same place on every
 * page, and the one thing that helps as a button. Without a way out on this phone there is no button.
 * [command] is to be run on the computer: it stands over [action], which copies it.
 *
 * @param title when the sentence needs a name over it ("Everything is committed")
 * @param live a screen reader says it by itself: something failed or changed while the page was open
 * @param more stands between the words and the button
 */
@Composable
fun PageNote(
    text: String?,
    modifier: Modifier = Modifier,
    title: String? = null,
    command: String? = null,
    action: String? = null,
    live: Boolean = false,
    more: (@Composable ColumnScope.() -> Unit)? = null,
    onAction: () -> Unit = {},
) {
    var copied by remember(command) { mutableStateOf(false) }
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(
        modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(start = 40.dp, end = 40.dp, top = 120.dp, bottom = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Column(
            if (live) Modifier.semantics { liveRegion = LiveRegionMode.Polite } else Modifier,
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            if (title != null) {
                Text(title, style = type.cardTitle, color = colors.foreground, textAlign = TextAlign.Center, modifier = Modifier.semantics { heading() })
            }
            if (text != null) {
                Text(
                    text = text,
                    style = if (title == null) type.listTitle else type.listTitle.copy(fontWeight = FontWeight.Normal),
                    color = if (title == null) colors.secondaryForeground else colors.mutedForeground,
                    textAlign = TextAlign.Center,
                )
            }
        }
        if (command != null) {
            Text(
                text = command,
                style = type.command,
                color = colors.foreground,
                modifier = Modifier.background(colors.muted, TroupeRadii.LgShape).padding(horizontal = 14.dp, vertical = 10.dp),
            )
        }
        more?.invoke(this)
        if (action != null) {
            TroupeButton(
                text = if (copied) "Copied" else action,
                onClick = {
                    copied = command != null
                    onAction()
                },
                variant = TroupeButtonVariant.Secondary,
                size = TroupeButtonSize.Phone,
            )
        }
    }
}

/** A page that reads what it shows. [label] is for a screen reader ("Loading history"). */
@Composable
fun PageLoading(label: String, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        TroupeSpinner(Modifier.semantics { contentDescription = label }, size = 20.dp)
    }
}
