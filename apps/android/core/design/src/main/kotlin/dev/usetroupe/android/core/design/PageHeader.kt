package dev.usetroupe.android.core.design

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.isSpecified
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * The top of a page: back, the title, its [actions] (one or two [HeaderAction]). 56dp, or 60dp with a
 * [line] under the title, which takes two lines at a large text size. No line under the header. The caller pads the status bar.
 *
 * @param onBack leave it out on the root of a tab; the title then is larger and starts at the text edge
 * @param lineBusy a spinner in the place of the lamp: the state in [line] is on its way to another
 * @param lineDot the 7dp lamp in front of [line]: `connection` when the computer is there. A screen reader
 *   does not see it, so [line] says the state in words ("Studio, offline")
 */
@Composable
fun PageHeader(
    title: String,
    modifier: Modifier = Modifier,
    onBack: (() -> Unit)? = null,
    line: CharSequence? = null,
    lineDot: Color = Color.Unspecified,
    lineBusy: Boolean = false,
    actions: @Composable RowScope.() -> Unit = {},
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Row(
        modifier
            .testTag(PAGE_HEADER)
            .fillMaxWidth()
            .heightIn(min = if (line == null) TroupeLayout.PageHeader else TroupeLayout.PageHeaderTwoLines)
            .padding(start = if (onBack == null) TroupeLayout.TextEdge else 6.dp, end = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (onBack != null) HeaderAction(TroupeIcons.ArrowLeft, "Back", onBack, Modifier.mirrorInRtl())
        Column(Modifier.weight(1f)) {
            NameLine(title, if (onBack == null) type.pageTitle else type.headerTitle, colors.foreground, Modifier.semantics { heading() })
            if (line != null) {
                val large = largeText()
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = if (large) Alignment.Top else Alignment.CenterVertically) {
                    // Beside the first of two lines.
                    val mark = if (large) Modifier.height(sizeOf("0", type.meta).height).wrapContentHeight() else Modifier
                    when {
                        lineBusy -> TroupeSpinner(mark, size = 11.dp, tint = colors.mutedForeground)
                        lineDot.isSpecified -> Box(mark.size(7.dp).background(lineDot, TroupeRadii.Full))
                    }
                    Text(line.annotated(), style = type.meta, color = colors.mutedForeground, maxLines = if (large) 2 else 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        actions()
    }
}

/** On the header of every page, whichever of the three it uses: a test finds it by this. */
const val PAGE_HEADER = "page-header"

/** An icon button in a header: 44dp with a 22dp icon. [label] is for a screen reader. */
@Composable
fun HeaderAction(icon: ImageVector, label: String, onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true) {
    TroupeIconButton(
        icon = icon,
        contentDescription = label,
        onClick = onClick,
        modifier = modifier,
        enabled = enabled,
        iconSize = 22.dp,
        tint = TroupeTheme.colors.secondaryForeground,
    )
}

/** The account in a header: two letters of its name in a 30dp circle, a person before the name is known. */
@Composable
fun HeaderAccount(initials: String?, label: String, onClick: () -> Unit) {
    if (initials.isNullOrBlank()) {
        HeaderAction(TroupeIcons.User, label, onClick)
        return
    }
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .size(TroupeTouch.Floor)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .size(30.dp)
                .background(colors.muted, TroupeRadii.Full)
                .border(TroupeHairline.Thin, colors.popoverEdge, TroupeRadii.Full),
            contentAlignment = Alignment.Center,
        ) {
            // The circle does not grow with the text size, so its two letters must not either.
            val size = with(LocalDensity.current) { 12.dp.toSp() }
            Text(
                text = initials.take(2),
                style = TroupeTheme.typography.row.copy(fontSize = size, lineHeight = size, fontWeight = FontWeight.Medium),
                color = colors.foreground,
                maxLines = 1,
            )
        }
    }
}

/** A header button that turns something on and off ("Wrap lines"): on the keycap while it is on. */
@Composable
fun HeaderToggle(icon: ImageVector, label: String, on: Boolean, onChange: (Boolean) -> Unit) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .size(TroupeTouch.Floor)
            .toggleable(value = on, interactionSource = null, indication = null, role = Role.Switch, onValueChange = onChange)
            .semantics { contentDescription = label }
            .then(if (on) Modifier.keycap(TroupeRadii.ButtonShape) else Modifier),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, tint = if (on) colors.foreground else colors.mutedForeground, modifier = Modifier.size(22.dp))
    }
}
