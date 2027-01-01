package dev.usetroupe.android.core.design.sheet

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics

@Composable
internal actual fun Beneath(covered: () -> Boolean, content: @Composable () -> Unit) =
    Box(Modifier.fillMaxSize().then(if (covered()) Modifier.clearAndSetSemantics {} else Modifier)) { content() }
