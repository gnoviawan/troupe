package dev.usetroupe.android.feature.chat

import androidx.compose.runtime.Composable
import dev.usetroupe.android.core.model.platform.Locale
import dev.usetroupe.android.core.model.platform.defaultLocale
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO

internal actual val ioDispatcher: CoroutineDispatcher = Dispatchers.IO

@Composable
internal actual fun phoneLocale(): Locale = defaultLocale()
