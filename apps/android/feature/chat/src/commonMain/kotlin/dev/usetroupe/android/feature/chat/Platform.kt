package dev.usetroupe.android.feature.chat

import androidx.compose.runtime.Composable
import dev.usetroupe.android.core.model.platform.Locale
import kotlinx.coroutines.CoroutineDispatcher

/** For work that waits for a disk or takes the processor for long. */
internal expect val ioDispatcher: CoroutineDispatcher

/** The language and region the phone writes dates in. */
@Composable
internal expect fun phoneLocale(): Locale
