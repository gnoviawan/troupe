package dev.usetroupe.android.feature.hosts

import androidx.compose.runtime.Composable

/** The phone's own way back, while [enabled]. */
@Composable
internal fun BackHandler(enabled: Boolean = true, onBack: () -> Unit) = androidx.activity.compose.BackHandler(enabled, onBack)
