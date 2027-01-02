package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * A page of rows about computers or devices: the header, then a column that scrolls, at most 640dp
 * wide and clear of the system bars and the keyboard. [over] is drawn on top, for sheets and modals.
 */
@Composable
internal fun HostsPage(
    title: String,
    onBack: () -> Unit,
    actions: @Composable RowScope.() -> Unit = {},
    over: @Composable BoxScope.() -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
        Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top))) {
            PageHeader(title, onBack = onBack, actions = actions)
            Column(
                Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .widthIn(max = 640.dp)
                    .padding(bottom = 24.dp + WindowInsets.safeDrawing.asPaddingValues().calculateBottomPadding()),
                content = content,
            )
        }
        over()
    }
}

/** The first line of a page about one computer: its lamp and name, then what the page is for. */
@Composable
internal fun ComputerLead(computer: String, connected: Boolean, text: String, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val lamp = if (connected) colors.connection else colors.mutedForeground.copy(alpha = 0.6f)
    Text(
        buildAnnotatedString {
            appendInlineContent(LAMP, " ")
            withStyle(SpanStyle(color = colors.secondaryForeground, fontWeight = FontWeight.Medium)) { append(computer) }
            append("  $text")
        },
        style = TroupeTheme.typography.listSecond.copy(lineHeight = 20.sp),
        color = colors.mutedForeground,
        inlineContent = mapOf(
            LAMP to InlineTextContent(Placeholder(13.sp, 7.sp, PlaceholderVerticalAlign.TextCenter)) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { Box(Modifier.size(7.dp).background(lamp, TroupeRadii.Full)) }
            },
        ),
        modifier = modifier.padding(start = TroupeLayout.TextEdge, end = TroupeLayout.TextEdge, bottom = 8.dp),
    )
}

private const val LAMP = "lamp"
