package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ToastClock
import dev.usetroupe.android.core.design.ToastMessage
import dev.usetroupe.android.core.design.TroupeToast

/** A short notice over the shell: the PWA's `toast.success` / `toast.error` (`components/ui/sonner.tsx`). */
@Immutable
data class ShellToast(
    /** A new id restarts the timer, so the same message shown twice stays for its full time. */
    val id: Long,
    val message: String,
    val error: Boolean,
) {
    companion object {
        const val DURATION_MS: Long = ToastClock.SHOW_MS
    }
}

/** The shell's notice at the bottom, drawn by the design system's [TroupeToast]. */
@Composable
fun BoxScope.ShellToastHost(toast: ShellToast?, onEvent: (ShellEvent) -> Unit) {
    TroupeToast(
        toast = toast?.let { ToastMessage(it.id, it.message, error = it.error) },
        onGone = { onEvent(ShellEvent.DismissToast) },
        modifier = Modifier
            .align(Alignment.BottomCenter)
            .windowInsetsPadding(WindowInsets.navigationBars.union(WindowInsets.ime))
            .padding(vertical = 12.dp)
            .testTag("shell-toast"),
    )
}
