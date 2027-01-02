package dev.usetroupe.android.core.design.sheet

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.LocalRowEnd
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.commandToRead
import dev.usetroupe.android.core.design.keyCovered
import dev.usetroupe.android.core.design.visible

/** A thing to read before you agree to it: a muted [label] over its [value], whole. [code] is in Paper Mono. */
@Composable
fun ReviewFact(label: String, value: String, modifier: Modifier = Modifier, code: Boolean = false) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(
        modifier
            .fillMaxWidth()
            .semantics(mergeDescendants = true) {}
            .padding(start = LocalTextEdge.current, top = 8.dp, end = LocalRowEnd.current, bottom = 8.dp),
    ) {
        Text(label, style = type.meta, color = colors.mutedForeground)
        Text(value, style = if (code) type.command else type.sheetRowTitle, color = colors.foreground, modifier = Modifier.padding(top = 1.dp))
    }
}

/** A [ReviewFact] where the key in an address is under dots until somebody taps the line. */
@Composable
fun CoveredFact(label: String, value: String, code: Boolean = false) {
    val whole = if (code) commandToRead(value) else visible(value)
    val covered = if (value.startsWith("http", ignoreCase = true)) keyCovered(whole) else whole
    var open by remember(whole) { mutableStateOf(false) }
    if (open || covered == whole) {
        ReviewFact(label, whole, code = code)
    } else {
        ReviewFact("$label. Tap to read all of it", covered, Modifier.clickable(role = Role.Button) { open = true }, code = code)
    }
}

/** What to know before you agree. [danger] has the red sign, else it is amber. */
@Composable
fun ReviewWarning(text: String, modifier: Modifier = Modifier, danger: Boolean = false) {
    val colors = TroupeTheme.colors
    Row(
        modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 5.dp)
            .background(colors.muted, RoundedCornerShape(14.dp))
            .semantics(mergeDescendants = true) {}
            .padding(horizontal = 14.dp, vertical = 11.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(
            TroupeIcons.AlertTriangle,
            contentDescription = null,
            tint = if (danger) colors.destructive else colors.warning,
            modifier = Modifier.size(18.dp),
        )
        Text(text, style = TroupeTheme.typography.listSecond, color = colors.secondaryForeground, modifier = Modifier.weight(1f))
    }
}
