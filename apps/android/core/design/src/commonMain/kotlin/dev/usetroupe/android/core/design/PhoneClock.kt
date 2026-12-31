package dev.usetroupe.android.core.design

import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine

/** The phone's own choice between 14:20 and 2:20 PM. The app reads it each time it comes to the front. */
object PhoneClock {
    private val _hours24 = MutableStateFlow(true)
    val hours24: StateFlow<Boolean> = _hours24.asStateFlow()

    fun set(hours24: Boolean) {
        _hours24.value = hours24
    }
}

/** The same value again when the person changed the phone's clock, for words that hold a time. */
fun <T> Flow<T>.againWithPhoneClock(): Flow<T> = combine(PhoneClock.hours24) { value, _ -> value }
