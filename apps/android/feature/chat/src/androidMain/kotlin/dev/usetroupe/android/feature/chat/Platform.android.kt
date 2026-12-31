package dev.usetroupe.android.feature.chat

import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalConfiguration
import dev.usetroupe.android.core.model.platform.Locale
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers

internal actual val ioDispatcher: CoroutineDispatcher = Dispatchers.IO

@Composable
internal actual fun phoneLocale(): Locale = LocalConfiguration.current.locales[0]
