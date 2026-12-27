package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.markdown.FormulaBlock
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalMarkdownActions
import dev.usetroupe.android.feature.chat.transcript.markdown.MdMath
import dev.usetroupe.android.feature.chat.transcript.markdown.ProseText
import dev.usetroupe.android.feature.chat.transcript.markdown.buildProse
import dev.usetroupe.android.feature.chat.transcript.markdown.proseStyle

/** `Math`: a formula on a line of its own, or as large as the words beside it. */
internal val ToolFormulas: Map<String, CardDrawing> = drawings {
    draw("Math") {
        val tex = it.text("tex")
        when {
            tex.isBlank() -> Unit
            it.on("inline") -> {
                val (colors, actions) = TroupeTheme.colors to LocalMarkdownActions.current
                val prose = remember(tex, colors, actions) { buildProse(listOf(MdMath(tex, display = false)), colors, actions) }
                ProseText(prose, proseStyle(), cardInk().fore, colors)
            }
            else -> FormulaBlock(tex, cardInk().fore, Modifier.fillMaxWidth())
        }
    }
}
