package dev.usetroupe.android.core.design

import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight

internal actual fun font(file: FontFile, weight: FontWeight, style: FontStyle, settings: FontVariation.Settings): Font {
    val id = when (file) {
        FontFile.Inter -> R.font.inter_variable
        FontFile.InterItalic -> R.font.inter_variable_italic
        FontFile.PaperMono -> R.font.paper_mono
    }
    return Font(id, weight, style, variationSettings = settings)
}

internal actual val NoFontPadding: PlatformTextStyle? = PlatformTextStyle(includeFontPadding = false)
