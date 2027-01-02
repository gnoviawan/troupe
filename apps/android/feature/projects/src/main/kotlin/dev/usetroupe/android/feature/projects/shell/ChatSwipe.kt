package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.gestures.DraggableState
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.swipeAway

/** TalkBack's name for a row's long press, also offered as a custom action. */
const val MORE_ACTIONS_LABEL: String = "More actions"

private val Nowhere = DraggableState {}

/**
 * What a chat's row does besides opening: hold it for its menu, swipe it to the start to archive it.
 * A screen reader gets both as actions of the row. They are set in one place because a node keeps only
 * the outermost list of actions, and [swipeAway] sets one of its own. In a [carousel] the drag belongs to what is around the row.
 */
internal fun Modifier.chatRowActions(onMore: (() -> Unit)?, onArchive: (() -> Unit)?, carousel: Boolean = false): Modifier {
    if (onMore == null && onArchive == null) return this
    val said = semantics {
        customActions = listOfNotNull(
            onMore?.let { CustomAccessibilityAction(MORE_ACTIONS_LABEL) { it(); true } },
            onArchive?.let { CustomAccessibilityAction(ChatMenuItem.Archive.label) { it(); true } },
        )
    }
    return when {
        onArchive != null -> said.swipeAway(ChatMenuItem.Archive.label, TroupeIcons.Archive, onGone = onArchive)
        carousel -> said
        // A row that stays still takes the sideways drag, or a slow try to swipe counts as a hold and opens the menu.
        else -> said.draggable(Nowhere, Orientation.Horizontal)
    }
}
