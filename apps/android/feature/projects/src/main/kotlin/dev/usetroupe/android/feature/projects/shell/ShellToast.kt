package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import kotlinx.coroutines.delay

/** A short notice over the shell: the PWA's `toast.success` / `toast.error` (`components/ui/sonner.tsx`). */
@Immutable
data class ShellToast(
    /** A new id restarts the timer, so the same message shown twice stays for its full time. */
    val id: Long,
    val message: String,
    val error: Boolean,
) {
    companion object {
        /** `duration={4000}` on the PWA's `Toaster`. */
        const val DURATION_MS: Long = 4_000
    }
}

/**
 * The toast card at the bottom of the shell (`sonner.css`): a `card` surface with a `border`
 * hairline and an 8dp radius, the status on the icon only (`destructive` for an error,
 * `success` otherwise), and a close button. It leaves after [ShellToast.DURATION_MS] and is read
 * out politely by TalkBack.
 */
@Composable
fun BoxScope.ShellToastHost(toast: ShellToast?, onEvent: (ShellEvent) -> Unit) {
    toast ?: return
    LaunchedEffect(toast.id) {
        delay(ShellToast.DURATION_MS)
        onEvent(ShellEvent.DismissToast)
    }
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .align(Alignment.BottomCenter)
            .windowInsetsPadding(WindowInsets.navigationBars.union(WindowInsets.ime))
            .padding(horizontal = 16.dp, vertical = 12.dp)
            .fillMaxWidth()
            .testTag("shell-toast")
            .background(colors.card, TroupeRadii.LgShape)
            .border(TroupeHairline.Regular, colors.border, TroupeRadii.LgShape)
            .semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }
            .padding(start = 16.dp, top = 4.dp, bottom = 4.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(
            if (toast.error) TroupeIcons.AlertCircle else TroupeIcons.CircleCheck,
            contentDescription = null,
            tint = if (toast.error) colors.destructive else colors.success,
            modifier = Modifier.size(16.dp),
        )
        Text(
            text = toast.message,
            style = TroupeTheme.typography.row,
            color = colors.foreground,
            modifier = Modifier.weight(1f).padding(vertical = 12.dp),
        )
        TroupeIconButton(
            icon = TroupeIcons.X,
            contentDescription = "Close toast",
            onClick = { onEvent(ShellEvent.DismissToast) },
            iconSize = 14.dp,
            tint = colors.mutedForeground,
        )
    }
}
