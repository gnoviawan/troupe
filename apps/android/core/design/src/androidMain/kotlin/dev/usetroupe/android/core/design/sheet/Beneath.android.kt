package dev.usetroupe.android.core.design.sheet

import androidx.compose.runtime.Composable

@Composable
internal actual fun Beneath(covered: () -> Boolean, content: @Composable () -> Unit) = content()
