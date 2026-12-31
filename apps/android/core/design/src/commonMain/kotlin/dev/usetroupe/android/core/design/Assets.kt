package dev.usetroupe.android.core.design

import androidx.compose.runtime.Composable

/** The files this module brings along, from one folder on every phone. */
internal fun interface Assets {
    /** The text of the file at [path] (`agent-icons/acp/manifest.json`), or null without one. */
    fun text(path: String): String?
}

@Composable
internal expect fun rememberAssets(): Assets
