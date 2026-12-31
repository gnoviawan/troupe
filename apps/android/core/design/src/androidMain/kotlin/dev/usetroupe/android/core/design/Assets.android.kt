package dev.usetroupe.android.core.design

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext

internal fun assetsOf(context: Context): Assets {
    val files = context.applicationContext.assets
    return Assets { path -> runCatching { files.open(path).bufferedReader().use { it.readText() } }.getOrNull() }
}

@Composable
internal actual fun rememberAssets(): Assets {
    val context = LocalContext.current
    return remember(context) { assetsOf(context) }
}
