package dev.usetroupe.spike.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.feature.chat.transcript.markdown.MdBlock
import dev.usetroupe.android.feature.chat.transcript.markdown.MdBlockquote
import dev.usetroupe.android.feature.chat.transcript.markdown.MdCode
import dev.usetroupe.android.feature.chat.transcript.markdown.MdCodeBlock
import dev.usetroupe.android.feature.chat.transcript.markdown.MdEmphasis
import dev.usetroupe.android.feature.chat.transcript.markdown.MdFilePath
import dev.usetroupe.android.feature.chat.transcript.markdown.MdGallery
import dev.usetroupe.android.feature.chat.transcript.markdown.MdHardBreak
import dev.usetroupe.android.feature.chat.transcript.markdown.MdHeading
import dev.usetroupe.android.feature.chat.transcript.markdown.MdImage
import dev.usetroupe.android.feature.chat.transcript.markdown.MdInline
import dev.usetroupe.android.feature.chat.transcript.markdown.MdLink
import dev.usetroupe.android.feature.chat.transcript.markdown.MdList
import dev.usetroupe.android.feature.chat.transcript.markdown.MdParagraph
import dev.usetroupe.android.feature.chat.transcript.markdown.MdStrike
import dev.usetroupe.android.feature.chat.transcript.markdown.MdStrong
import dev.usetroupe.android.feature.chat.transcript.markdown.MdTable
import dev.usetroupe.android.feature.chat.transcript.markdown.MdText
import dev.usetroupe.android.feature.chat.transcript.markdown.MdThematicBreak
import dev.usetroupe.android.feature.chat.transcript.markdown.MdUrlChip

private val LinkBlue = Color(0xFF2563EB)

@Composable
internal fun MarkdownBlocks(blocks: List<MdBlock>) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        blocks.forEach { MarkdownBlock(it) }
    }
}

@Composable
private fun MarkdownBlock(block: MdBlock) {
    val type = MaterialTheme.typography
    when (block) {
        is MdParagraph -> Text(inlineText(block.inlines), style = type.bodyLarge)
        is MdHeading -> Text(
            inlineText(block.inlines),
            style = if (block.level <= 2) type.titleLarge else type.titleMedium,
            fontWeight = FontWeight.SemiBold,
        )
        is MdList -> Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            block.items.forEachIndexed { index, item ->
                Row {
                    val marker = when {
                        item.task == true -> "☑"
                        item.task == false -> "☐"
                        block.ordered -> "${block.start + index}."
                        else -> "•"
                    }
                    Text(marker, style = type.bodyLarge, modifier = Modifier.width(24.dp))
                    Box(Modifier.weight(1f)) { MarkdownBlocks(item.blocks) }
                }
            }
        }
        is MdBlockquote -> Row(Modifier.height(IntrinsicSize.Min)) {
            Box(Modifier.width(3.dp).fillMaxHeight().background(MaterialTheme.colorScheme.outlineVariant))
            Spacer(Modifier.width(12.dp))
            Box(Modifier.weight(1f)) { MarkdownBlocks(block.blocks) }
        }
        MdThematicBreak -> HorizontalDivider()
        is MdCodeBlock -> Text(
            block.code,
            fontFamily = FontFamily.Monospace,
            fontSize = 13.sp,
            modifier = Modifier
                .fillMaxWidth()
                .background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(10.dp))
                .horizontalScroll(rememberScrollState())
                .padding(12.dp),
        )
        is MdTable -> Column {
            (listOf(block.header) + block.rows).forEachIndexed { row, cells ->
                Row {
                    cells.forEach { cell ->
                        Text(
                            inlineText(cell),
                            style = type.bodyMedium,
                            fontWeight = if (row == 0) FontWeight.SemiBold else null,
                            modifier = Modifier.weight(1f).padding(vertical = 6.dp),
                        )
                    }
                }
                HorizontalDivider()
            }
        }
        is MdGallery -> Text("${block.images.size} images", style = type.bodyMedium)
    }
}

private fun inlineText(nodes: List<MdInline>): AnnotatedString = buildAnnotatedString { appendInlines(nodes) }

private fun AnnotatedString.Builder.appendInlines(nodes: List<MdInline>) {
    for (node in nodes) {
        when (node) {
            is MdText -> append(node.text)
            is MdStrong -> withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) { appendInlines(node.children) }
            is MdEmphasis -> withStyle(SpanStyle(fontStyle = FontStyle.Italic)) { appendInlines(node.children) }
            is MdStrike -> withStyle(SpanStyle(textDecoration = TextDecoration.LineThrough)) { appendInlines(node.children) }
            is MdCode -> withStyle(SpanStyle(fontFamily = FontFamily.Monospace, background = Color(0x14000000))) { append(node.code) }
            is MdLink -> withStyle(SpanStyle(color = LinkBlue)) { appendInlines(node.children) }
            is MdUrlChip -> withStyle(SpanStyle(color = LinkBlue)) { append(node.url) }
            is MdFilePath -> withStyle(SpanStyle(color = LinkBlue, fontFamily = FontFamily.Monospace)) { append(node.label) }
            is MdImage -> append("[${node.alt}]")
            MdHardBreak -> append("\n")
        }
    }
}
