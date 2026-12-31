package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.remember
import dev.usetroupe.android.core.model.platform.uptimeMillis

/** The buttons of the composer that stand in for each other in one place. */
internal enum class ComposerTool { Add, CancelDictation, Dictate, Use, Send, Queue, Steer, Stop }

/**
 * One place of the composer where buttons take turns. A tap that was meant for the button before must not
 * press the one that took its place, so that one lets taps through only after a moment
 * ([permissionTapAllowed], as an answer to a new request does).
 */
@Stable
internal class SharedPlace {
    private var tool: ComposerTool? = null
    private var since = -PERMISSION_ACTIVATION_GUARD_MS

    /** [next] stands here now. Null is nothing to press: what comes after it still waits for the one before. */
    fun holds(next: ComposerTool?) {
        if (next == tool) return
        if (tool != null) since = uptimeMillis()
        tool = next
    }

    fun tap(action: () -> Unit) {
        if (permissionTapAllowed(since, uptimeMillis())) action()
    }
}

@Composable
internal fun rememberSharedPlace(tool: ComposerTool?): SharedPlace {
    val place = remember { SharedPlace() }
    SideEffect { place.holds(tool) }
    return place
}
