package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.tooling.preview.Preview
import dev.usetroupe.android.core.design.TroupeTheme

@Composable
private fun PreviewFrame(content: @Composable () -> Unit) {
    TroupeTheme(dark = true, reducedMotion = true) {
        Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { content() }
    }
}

@Preview(widthDp = 412, heightDp = 915)
@Composable
private fun ComposerPermissionPreview() = PreviewFrame {
    ComposerScreen(ComposerFakes.composerPermission, onEvent = {})
}

@Preview(widthDp = 412, heightDp = 915)
@Composable
private fun ComposerModelSheetPreview() = PreviewFrame {
    ComposerScreen(ComposerFakes.composerModelSheet, onEvent = {})
}

@Preview(widthDp = 412, heightDp = 915)
@Composable
private fun HomeComposerPreview() = PreviewFrame {
    HomeComposer(ComposerFakes.launcher, onEvent = {}, opening = rememberComposerOpening(open = true))
}
