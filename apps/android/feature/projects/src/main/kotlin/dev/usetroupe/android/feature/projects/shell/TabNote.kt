package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * A tab with nothing to list: one sentence, and the one thing that helps as a button. Without a way
 * out on this phone there is no button.
 */
@Composable
fun TabNote(text: String, modifier: Modifier = Modifier, action: String? = null, onAction: () -> Unit = {}) {
    Column(
        modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(start = 40.dp, end = 40.dp, top = 120.dp, bottom = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text(
            text = text,
            style = TroupeTheme.typography.listTitle,
            color = TroupeTheme.colors.secondaryForeground,
            textAlign = TextAlign.Center,
        )
        if (action != null) {
            TroupeButton(text = action, onClick = onAction, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone)
        }
    }
}
