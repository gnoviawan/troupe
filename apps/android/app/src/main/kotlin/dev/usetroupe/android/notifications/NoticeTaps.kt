package dev.usetroupe.android.notifications

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

/** The tapped notification the app has not followed yet. A newer tap replaces an older one. */
class NoticeTaps {
    private val _pending = MutableStateFlow<ChatPlace?>(null)
    val pending: StateFlow<ChatPlace?> = _pending.asStateFlow()

    fun tap(place: ChatPlace) {
        _pending.value = place
    }

    /** [place] is on screen, or its computer is gone. */
    fun done(place: ChatPlace) = _pending.update { it.takeIf { newer -> newer != place } }
}
