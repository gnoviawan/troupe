package dev.usetroupe.android.core.design

import androidx.collection.LruCache
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import kotlinx.coroutines.DelicateCoroutinesApi
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.newSingleThreadContext
import kotlinx.coroutines.withContext

/** A thread of their own, so no file from outside ever holds up the logos of the app. */
@OptIn(DelicateCoroutinesApi::class, ExperimentalCoroutinesApi::class)
private val bundledLogos = newSingleThreadContext("logos")

/** One at a time: a file that takes seconds then holds up others of its kind and nothing else. */
private val otherLogos = Dispatchers.Default.limitedParallelism(1)

/** What was drawn, for the main thread: a row that scrolls back in has its logo in the first frame. */
private val drawnLogos = LruCache<LogoKey, LogoPicture>(128)

/** Skia cannot be stopped while it draws, so it never does on the main thread. */
@Composable
internal actual fun rememberLogo(key: LogoKey, isBundled: () -> Boolean, draw: () -> LogoPicture): LogoPicture? {
    var logo by remember(key) { mutableStateOf(drawnLogos[key]) }
    LaunchedEffect(key) {
        if (logo != null) return@LaunchedEffect
        val thread = if (withContext(bundledLogos) { isBundled() }) bundledLogos else otherLogos
        logo = withContext(thread) { draw() }.also { drawnLogos.put(key, it) }
    }
    return logo
}
