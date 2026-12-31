package dev.usetroupe.android.core.design

import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.platform.Font

private val inter by lazy { fontBytes("inter_variable.ttf") }
private val interItalic by lazy { fontBytes("inter_variable_italic.ttf") }
private val paperMono by lazy { fontBytes("paper_mono.ttf") }

internal actual fun font(file: FontFile, weight: FontWeight, style: FontStyle, settings: FontVariation.Settings): Font {
    val bytes = {
        when (file) {
            FontFile.Inter -> inter
            FontFile.InterItalic -> interItalic
            FontFile.PaperMono -> paperMono
        }
    }
    return Font(file.name, bytes, weight, style, settings)
}

internal actual val NoFontPadding: PlatformTextStyle? = null
