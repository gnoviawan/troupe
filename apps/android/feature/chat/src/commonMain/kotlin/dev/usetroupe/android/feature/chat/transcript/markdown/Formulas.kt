package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.MutableIntState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth
import com.hrm.latex.parser.LatexParser
import com.hrm.latex.parser.ParseDiagnostic
import com.hrm.latex.parser.visitor.AccessibilityVisitor
import com.hrm.latex.renderer.measure.LatexMeasurerState
import com.hrm.latex.renderer.measure.rememberLatexMeasurer
import com.hrm.latex.renderer.model.LatexConfig
import com.hrm.latex.renderer.model.LatexTheme
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.ContentMemo
import kotlin.math.ceil
import kotlin.math.roundToInt

/** A formula that can be drawn: its TeX, and what TalkBack says for it. */
@Immutable
internal data class Formula(val tex: String, val spoken: String)

internal object Formulas {
    /** The longest formula that is drawn, in characters. */
    const val LONGEST = 4_000

    private class Read(val formula: Formula?)

    private val memo = ContentMemo<Pair<String, Boolean>, Read>(128)

    /** [tex] to draw, or null for one that does not read as a formula: that shows its source. */
    fun read(tex: String, display: Boolean): Formula? = memo.getOrPut(tex to display) { Read(parse(tex, display)) }.formula

    private fun parse(tex: String, display: Boolean): Formula? {
        val meant = repairedTex(tex).trim()
        if (meant.isEmpty() || meant.length > LONGEST) return null
        // Source from an agent: whatever the parser throws at it, the reader gets the source.
        return runCatching {
            val read = LatexParser().parseWithDiagnostics(meant)
            if (read.diagnostics.any { it.severity != ParseDiagnostic.Severity.INFO }) return null
            val spoken = AccessibilityVisitor.describe(read.document).ifBlank { meant }
            Formula(if (display) meant else "\\textstyle $meant", spoken)
        }.getOrNull()
    }
}

/** The empty room the library leaves on each side of a formula, in parts of the font size. */
private const val LIBRARY_SIDE = 0.15f

internal fun formulaId(index: Int) = "md-formula-$index"

/** A line grows with a tall formula in it, and keeps its height without one. */
internal fun TextStyle.growingLines(): TextStyle = copy(
    lineHeightStyle = LineHeightStyle(
        alignment = lineHeightStyle?.alignment ?: LineHeightStyle.Alignment.Center,
        trim = lineHeightStyle?.trim ?: LineHeightStyle.Trim.None,
        mode = LineHeightStyle.Mode.Minimum,
    ),
)

/** Keeps the widest this text may be in [room]. */
internal fun Modifier.reportsRoom(room: MutableIntState): Modifier = layout { measurable, constraints ->
    if (constraints.hasBoundedWidth) room.intValue = constraints.maxWidth
    val placed = measurable.measure(constraints)
    layout(placed.width, placed.height) { placed.place(0, 0) }
}

@Composable
private fun formulaDrawer(size: TextUnit, color: Color): LatexMeasurerState =
    rememberLatexMeasurer(remember(size, color) { LatexConfig(fontSize = size, theme = LatexTheme.light(color = color)) })

/** The inline content of [formulas] in text of [style], each on the text's baseline and at most [room] pixels wide. */
@Composable
internal fun formulaContent(formulas: List<Formula>, style: TextStyle, color: Color, room: Int): Map<String, InlineTextContent> {
    val drawer = formulaDrawer(style.fontSize, color)
    val measurer = rememberTextMeasurer(cacheSize = 1)
    val density = LocalDensity.current
    return remember(formulas, drawer, measurer, density, style, room) {
        val side = with(density) { style.fontSize.toPx() } * LIBRARY_SIDE
        val line = measurer.measure("x", style.copy(lineHeight = TextUnit.Unspecified))
        // Text is centred on a placeholder; this is how far that centre is above the baseline.
        val centre = (line.firstBaseline - (line.size.height - line.firstBaseline)) / 2f
        formulas.withIndex().mapNotNull { (index, formula) ->
            val size = drawer.measure(formula.tex) ?: return@mapNotNull null
            val drawn = drawer.inlineContent(formula.tex) ?: return@mapNotNull null
            val height = 2 * maxOf(size.baselinePx - centre, size.heightPx - size.baselinePx + centre)
            val top = height / 2 + centre - size.baselinePx
            val width = ceil(size.widthPx - 2 * side)
            val wide = width > room
            formulaId(index) to with(density) {
                InlineTextContent(
                    Placeholder(minOf(width, room.toFloat()).toSp(), height.toSp(), PlaceholderVerticalAlign.TextCenter),
                ) {
                    Box(
                        Modifier
                            // The paragraph's own text says it.
                            .clearAndSetSemantics {}
                            .then(if (wide) Modifier.horizontalScroll(rememberScrollState()) else Modifier)
                            .atOwnSize(side.roundToInt(), top.roundToInt()),
                    ) { drawn.children(formula.tex) }
                }
            }
        }.toMap()
    }
}

/** Lays its content out as large as it is but for [side] pixels left and right, [top] pixels down. */
private fun Modifier.atOwnSize(side: Int, top: Int): Modifier = layout { measurable, constraints ->
    val placed = measurable.measure(Constraints())
    layout(constraints.constrainWidth(placed.width - 2 * side), constraints.constrainHeight(placed.height + top)) { placed.place(-side, top) }
}

/** The formula [tex] in the middle of a line of its own: it scrolls sideways when it is wider than the text around it. */
@Composable
internal fun FormulaBlock(tex: String, color: Color, modifier: Modifier = Modifier) {
    val formula = remember(tex) { Formulas.read(tex, display = true) }
    val size = proseStyle().fontSize
    val drawn = formulaDrawer(size, color).let { drawer -> remember(formula, drawer) { formula?.let { drawer.inlineContent(it.tex) } } }
    if (formula == null || drawn == null) {
        Text(repairedTex(tex).trim(), style = TroupeTheme.typography.code, color = TroupeTheme.colors.mutedForeground, modifier = modifier.fillMaxWidth())
        return
    }
    Box(modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        Box(Modifier.horizontalScroll(rememberScrollState()).clearAndSetSemantics { contentDescription = formula.spoken }) { drawn.children(formula.tex) }
    }
}
