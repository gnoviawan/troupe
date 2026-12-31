package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsPropertyReceiver
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.design.TroupeTheme
import kotlin.math.PI
import kotlin.math.atan2

/**
 * An `Svg`: shapes and labels in the drawing's own units, fitted to the card's width. A shape on its
 * own draws on a small 0 to 100 grid. What is not a shape draws under it.
 */
@Composable
internal fun CardScope.Drawing(element: CardElement) {
    val alone = element.name in ShapeNames
    val (shapes, rest) = remember(element) {
        if (alone) listOf(element) to emptyList() else element.children.withIndex().partition { (_, child) -> isShape(child) }
            .let { (shapes, rest) -> shapes.map { it.value as CardElement } to rest }
    }
    val marks = remember(element) { Marks(shapes) }
    val view = remember(element) { ViewBox.of(element.text("viewBox")).takeUnless { alone } ?: ViewBox.Default }
    val label = element.text("label").ifEmpty { marks.all.filterIsInstance<Mark.Label>().joinToString { it.words } }
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
        // Without a width it fills the card up to half as large again as its units, so its words stay
        // in scale.
        val natural = if (alone) 160.dp else (view.width * 1.5).coerceIn(280.0, 2000.0).dp
        val width = when (val asked = element.length("width")) {
            is CardLength.Fixed -> Modifier.width(asked.size)
            is CardLength.Share -> Modifier.fillMaxWidth(asked.part)
            null -> Modifier.widthIn(max = natural).fillMaxWidth()
        }
        val tall = (element.length("height") as? CardLength.Fixed)?.size?.takeIf { it > 0.dp }
        val shape = if (tall != null) Modifier.height(tall) else Modifier.aspectRatio((view.width / view.height).coerceIn(0.05, 50.0).toFloat())
        Picture(marks.all, view, width.then(shape).semantics { if (label.isNotEmpty()) picture(label) })
        if (marks.cut) CardWords("Some of this drawing is not shown.", axisStyle(), cardInk().quiet)
        for ((n, child) in rest) Box(Modifier.fillMaxWidth()) { Draw(child, n) }
    }
}

private fun isShape(value: CardValue): Boolean = value is CardElement && value.name in ShapeNames

private fun SemanticsPropertyReceiver.picture(label: String) {
    role = Role.Image
    contentDescription = label
}

@Composable
private fun Picture(marks: List<Mark>, view: ViewBox, modifier: Modifier) {
    val colors = TroupeTheme.colors
    val fore = cardInk().fore
    val measurer = rememberTextMeasurer(cacheSize = 0)
    val font = TroupeTheme.typography.body

    fun ink(name: String): Color? = if (name.isEmpty()) fore else cardColor(colors, name)
    // Inside a drawing "surface" is a tint, as behind anything else, since a label may lie on it.
    fun filling(name: String): Color? = if (name == "surface" || name == "surface-strong") cardFill(colors, name) else ink(name)
    Spacer(
        modifier.clipToBounds().drawWithCache {
            val fit = view.fit(size.width.toDouble(), size.height.toDouble())
            val draws: List<DrawScope.() -> Unit> = marks.map { mark ->
                val at = fit after mark.at
                when (mark) {
                    is Mark.Shape -> {
                        val path = mark.outline.path(at)
                        val fill = mark.fill?.let(::filling)?.over(mark.opacity)
                        val stroke = mark.stroke?.let(::ink)?.over(mark.opacity)
                        val style = Stroke((mark.width * at.growth).toFloat(), cap = StrokeCap.Round, join = StrokeJoin.Round);
                        {
                            if (fill != null) drawPath(path, fill)
                            if (stroke != null) drawPath(path, stroke, style = style)
                        }
                    }
                    is Mark.Label -> label(mark, at, (ink(mark.fill) ?: fore).over(mark.opacity), measurer, font)
                }
            }
            onDrawBehind { draws.forEach { it() } }
        },
    )
}

private fun Color.over(opacity: Float): Color = copy(alpha = alpha * opacity)

private fun List<Piece>.path(at: Placing): Path = Path().also { path ->
    for (piece in this) {
        when (piece) {
            is Piece.Move -> at(piece.to).let { path.moveTo(it.x, it.y) }
            is Piece.Line -> at(piece.to).let { path.lineTo(it.x, it.y) }
            is Piece.Quad -> {
                val (by, to) = at(piece.by) to at(piece.to)
                path.quadraticTo(by.x, by.y, to.x, to.y)
            }
            is Piece.Cubic -> {
                val (from, by) = at(piece.from) to at(piece.by)
                val to = at(piece.to)
                path.cubicTo(from.x, from.y, by.x, by.y, to.x, to.y)
            }
            Piece.Close -> path.close()
        }
    }
}

/**
 * A label at its place, as large and as far turned as the groups around it say. One that leans or is
 * mirrored stays upright letters, as on the desktop. Its size is the drawing's, not the reader's text
 * size, so that it stays where it was drawn.
 */
private fun label(label: Mark.Label, at: Placing, ink: Color, measurer: TextMeasurer, font: TextStyle): DrawScope.() -> Unit {
    // One sp is one pixel here.
    val style = font.copy(fontSize = (label.size * at.growth).coerceIn(1.0, 4000.0).sp, lineHeight = 1.2.em, fontWeight = FontWeight(label.weight))
    val words = measurer.measure(label.words, style, softWrap = false, maxLines = 1, density = Density(1f))
    val spot = at(label.spot)
    val turn = (atan2(at.b, at.a) * 180 / PI).toFloat()
    val corner = spot - Offset(words.size.width * label.anchor, words.firstBaseline)
    return { rotate(turn, pivot = spot) { drawText(words, ink, corner) } }
}
