package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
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
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * A tab with nothing to list: one sentence, and the one thing that helps as a button. Without a way
 * out on this phone there is no button. [command] is to be run on the computer: it stands over [action],
 * which copies it.
 */
@Composable
fun TabNote(text: String, modifier: Modifier = Modifier, command: String? = null, action: String? = null, onAction: () -> Unit = {}) {
    var copied by remember(command) { mutableStateOf(false) }
    val colors = TroupeTheme.colors
    Column(
        modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(start = 40.dp, end = 40.dp, top = 120.dp, bottom = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text(
            text = text,
            style = TroupeTheme.typography.listTitle,
            color = colors.secondaryForeground,
            textAlign = TextAlign.Center,
        )
        if (command != null) {
            Text(
                text = command,
                style = TroupeTheme.typography.command,
                color = colors.foreground,
                modifier = Modifier.background(colors.muted, TroupeRadii.LgShape).padding(horizontal = 14.dp, vertical = 10.dp),
            )
        }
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
