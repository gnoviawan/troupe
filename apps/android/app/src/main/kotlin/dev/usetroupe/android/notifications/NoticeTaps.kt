package dev.usetroupe.android.notifications

import androidx.lifecycle.ViewModel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

/**
 * The tapped notification the app has not followed yet. A newer tap replaces an older one. A model,
 * so turning the phone while the app starts does not lose the tap.
 */
class NoticeTaps : ViewModel() {
    private val _pending = MutableStateFlow<ChatPlace?>(null)
    val pending: StateFlow<ChatPlace?> = _pending.asStateFlow()

    /** A notification said where to go, so the last chat is not what the person wants to see. */
    var tapped = false
        private set

    fun tap(place: ChatPlace) {
        tapped = true
        _pending.value = place
    }

    /** [place] is on screen, or its computer is gone. */
    fun done(place: ChatPlace) = _pending.update { it.takeIf { newer -> newer != place } }
}
