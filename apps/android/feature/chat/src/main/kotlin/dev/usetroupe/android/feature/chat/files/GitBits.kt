package dev.usetroupe.android.feature.chat.files

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.SemanticsPropertyReceiver
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTypography
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.feature.chat.work.BackTopBar
import dev.usetroupe.android.feature.chat.work.ChangedFileStatus
import dev.usetroupe.android.feature.chat.work.pressFill

/**
 * The Files and Git screens' text roles beyond the 15sp floor, from the approved phone mockup
 * (the same sizes the shell screens use). Built once, not per recomposition.
 */
internal object GitText {
    private val base = TroupeTypography.Default
    val rowTitle: TextStyle = base.row.copy(fontSize = 15.sp, lineHeight = 21.sp, fontWeight = FontWeight.Medium)
    val meta: TextStyle = base.row.copy(fontSize = 13.sp, lineHeight = 18.sp)
    val time: TextStyle = base.numeric.copy(fontSize = 12.sp, lineHeight = 16.sp)
    val stat: TextStyle = base.numeric.copy(fontSize = 13.sp, lineHeight = 18.sp, fontWeight = FontWeight.Medium)
    val pill: TextStyle = base.row.copy(fontSize = 12.sp, lineHeight = 16.sp, fontWeight = FontWeight.Medium)
    val sectionLabel: TextStyle = base.row.copy(fontSize = 13.sp, lineHeight = 18.sp, fontWeight = FontWeight.Medium)
    val chip: TextStyle = base.row.copy(fontSize = 14.sp, lineHeight = 20.sp)
    val chipOn: TextStyle = chip.copy(fontWeight = FontWeight.Medium)
    val count: TextStyle = base.numeric.copy(fontSize = 12.sp, lineHeight = 16.sp)
    val hash: TextStyle = base.code.copy(fontSize = 12.sp, lineHeight = 18.sp)
    val hashLarge: TextStyle = base.code.copy(fontSize = 14.sp, lineHeight = 21.sp)
    val codeRow: TextStyle = base.code.copy(fontSize = 13.sp, lineHeight = 20.sp)
    val lineNumber: TextStyle = base.code.copy(fontSize = 11.sp, lineHeight = 20.sp)
    val subject: TextStyle = base.row.copy(
        fontSize = 20.sp,
        lineHeight = 26.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = (-0.2).sp,
    )
    val body: TextStyle = base.body.copy(lineHeight = 22.sp)
    val action: TextStyle = base.row.copy(fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium)
}

private val CardRadius: Dp = 16.dp

/**
 * One slice of a `.list` card: the `card` fill with a 0.5dp `border` ring. [first] rounds and rings
 * the top, [last] the bottom, so the rows of one card can be separate lazy items with stable keys.
 */
internal fun Modifier.cardSegment(first: Boolean = true, last: Boolean = true): Modifier = composed {
    val colors = TroupeTheme.colors
    val top = if (first) CardRadius else 0.dp
    val bottom = if (last) CardRadius else 0.dp
    val shape = RoundedCornerShape(topStart = top, topEnd = top, bottomStart = bottom, bottomEnd = bottom)
    val ring = colors.border
    if (first && last) {
        background(colors.card, shape).border(TroupeHairline.Thin, ring, shape).clip(shape)
    } else {
        background(colors.card, shape)
            .clipToBounds()
            .drawBehind {
                // An open edge's ring runs past the slice, so only the sides and the rounded end show.
                val stroke = TroupeHairline.Thin.toPx()
                val radius = CardRadius.toPx()
                val y0 = if (first) stroke / 2f else -radius * 2f
                val y1 = if (last) size.height - stroke / 2f else size.height + radius * 2f
                drawRoundRect(
                    color = ring,
                    topLeft = Offset(stroke / 2f, y0),
                    size = Size(size.width - stroke, y1 - y0),
                    cornerRadius = CornerRadius(radius),
                    style = Stroke(stroke),
                )
            }
            .clip(shape)
    }
}

/** `.sh`: a section label over a card, with an optional trailing count or stat. */
@Composable
internal fun GitSectionLabel(text: String, modifier: Modifier = Modifier, trailing: (@Composable () -> Unit)? = null) {
    val colors = TroupeTheme.colors
    Row(
        modifier
            .fillMaxWidth()
            .padding(start = 20.dp, end = 20.dp, top = 14.dp, bottom = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = text,
            style = GitText.sectionLabel,
            color = colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).semantics { heading() },
        )
        trailing?.invoke()
    }
}

/** The dimmed middle dot between meta segments (`.sep`). */
@Composable
internal fun GitMetaDot() {
    Text(text = "·", style = GitText.meta, color = TroupeTheme.colors.mutedForeground.copy(alpha = 0.5f))
}

/** A changed file's status word ink: added green, deleted red, any other change `diff-modified`. */
@Composable
internal fun statusInk(status: ChangedFileStatus): Color {
    val colors = TroupeTheme.colors
    return when (status) {
        ChangedFileStatus.Added, ChangedFileStatus.Untracked -> colors.diffAddedForeground
        ChangedFileStatus.Deleted -> colors.destructive
        ChangedFileStatus.Modified, ChangedFileStatus.Renamed, ChangedFileStatus.Staged -> colors.diffModified
    }
}

/** The folder a row shows; a file at the top of the checkout reads "repo root". */
internal fun folderLabel(dir: String): String = dir.ifEmpty { "repo root" }

/**
 * [text] with every occurrence of [query] marked in [mark]: case-insensitive unless [matchCase].
 * A neutral shade, never a hue, so it reads the same next to diff colours.
 */
internal fun markMatches(text: String, query: String, matchCase: Boolean, mark: SpanStyle): AnnotatedString {
    if (query.isEmpty()) return AnnotatedString(text)
    return buildAnnotatedString {
        var start = 0
        while (start < text.length) {
            val hit = text.indexOf(query, start, ignoreCase = !matchCase)
            if (hit < 0) break
            append(text, start, hit)
            withStyle(mark) { append(text, hit, hit + query.length) }
            start = hit + query.length
        }
        if (start < text.length) append(text, start, text.length)
    }
}

/** `.f-hl`: the matched part, in the foreground on the neutral search shade, semibold. */
@Composable
internal fun matchMark(): SpanStyle {
    val colors = TroupeTheme.colors
    return SpanStyle(color = colors.foreground, background = colors.searchMatch, fontWeight = FontWeight.SemiBold)
}

/**
 * The search well (`.f-q`): a rounded `secondary` field with the glyph, a clear button once typed
 * in, and a small spinner while [busy]. [autoFocus] raises the keyboard on first composition.
 */
@Composable
internal fun GitSearchField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    label: String,
    modifier: Modifier = Modifier,
    autoFocus: Boolean = false,
    busy: Boolean = false,
) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(22.dp)
    val style = TroupeTheme.typography.field.copy(color = colors.foreground)
    val focus = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    if (autoFocus) LaunchedEffect(Unit) { focus.requestFocus() }
    Row(
        modifier
            .heightIn(min = 44.dp)
            .background(colors.secondary, shape)
            .border(TroupeHairline.Thin, colors.popoverEdge, shape)
            .padding(start = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Search, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            singleLine = true,
            textStyle = style,
            cursorBrush = SolidColor(colors.foreground),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                imeAction = ImeAction.Search,
            ),
            keyboardActions = KeyboardActions(onSearch = { focusManager.clearFocus() }),
            modifier = Modifier
                .weight(1f)
                .padding(vertical = 10.dp)
                .focusRequester(focus)
                .semantics { contentDescription = label },
            decorationBox = { inner ->
                Box(contentAlignment = Alignment.CenterStart) {
                    if (value.isEmpty()) {
                        Text(text = placeholder, style = style, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    inner()
                }
            },
        )
        if (busy) TroupeSpinner(size = 14.dp, modifier = Modifier.semantics { contentDescription = "Searching" })
        if (value.isNotEmpty()) {
            TroupeIconButton(
                icon = TroupeIcons.X,
                contentDescription = "Clear",
                onClick = { onValueChange("") },
                size = 40.dp,
                iconSize = 16.dp,
                tint = colors.mutedForeground,
            )
        } else {
            Spacer(Modifier.width(14.dp))
        }
    }
}

/**
 * [BackTopBar] with one trailing icon action. The action's cell carries the same bottom hairline so
 * the rule runs the full width.
 */
@Composable
internal fun GitTopBar(
    title: String,
    subtitle: String?,
    onBack: () -> Unit,
    action: (@Composable () -> Unit)? = null,
) {
    if (action == null) {
        BackTopBar(title = title, subtitle = subtitle, onBack = onBack)
        return
    }
    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min)) {
        BackTopBar(title = title, subtitle = subtitle, onBack = onBack, modifier = Modifier.weight(1f))
        Box(
            Modifier
                .fillMaxHeight()
                .hairlineBottom(TroupeTheme.colors.border.copy(alpha = 0.6f), TroupeHairline.Regular)
                .padding(end = 4.dp),
            contentAlignment = Alignment.Center,
        ) { action() }
    }
}

/** A centred muted line: hints, empty results. */
@Composable
internal fun GitNote(text: String, modifier: Modifier = Modifier, title: String? = null) {
    val colors = TroupeTheme.colors
    Column(
        modifier.fillMaxWidth().padding(horizontal = 32.dp, vertical = 48.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        if (title != null) {
            Text(title, style = GitText.rowTitle, color = colors.foreground, textAlign = TextAlign.Center)
        }
        Text(text, style = TroupeTheme.typography.body, color = colors.mutedForeground, textAlign = TextAlign.Center)
    }
}

/** A read that failed: the real error text in `destructive`, announced once. */
@Composable
internal fun GitError(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = TroupeTheme.typography.body,
        color = TroupeTheme.colors.destructive,
        textAlign = TextAlign.Center,
        modifier = modifier
            .fillMaxWidth()
            .semantics { liveRegion = LiveRegionMode.Assertive }
            .padding(horizontal = 32.dp, vertical = 48.dp),
    )
}

/** A muted spinner centred in the space it is given, labelled for TalkBack. */
@Composable
internal fun GitLoading(label: String, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().padding(vertical = 48.dp), contentAlignment = Alignment.Center) {
        TroupeSpinner(size = 20.dp, modifier = Modifier.semantics { contentDescription = label })
    }
}

/** A 32dp lead cell holding a 21dp muted glyph (`.f-gl`). */
@Composable
internal fun GitGlyph(icon: ImageVector) {
    Box(Modifier.size(32.dp), contentAlignment = Alignment.Center) {
        Icon(icon, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(21.dp))
    }
}

/**
 * A pill chip (`.chip`): a 0.5dp edge ring, and the 10% foreground fill when [on]. The visible pill
 * is 34dp (it grows with the font); the tap target is 48dp tall.
 */
@Composable
internal fun GitChip(
    text: String,
    on: Boolean,
    onClick: () -> Unit,
    a11y: SemanticsPropertyReceiver.() -> Unit,
    count: String? = null,
) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(17.dp)
    val interaction = remember { MutableInteractionSource() }
    Box(
        Modifier
            .heightIn(min = 48.dp)
            .clickable(interactionSource = interaction, indication = null, onClick = onClick)
            .semantics(mergeDescendants = true, properties = a11y),
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier
                .heightIn(min = 34.dp)
                .background(
                    if (on) colors.foreground.copy(alpha = 0.10f) else pressFill(interaction),
                    shape,
                )
                .border(TroupeHairline.Thin, colors.popoverEdge, shape)
                .padding(horizontal = 14.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text,
                style = if (on) GitText.chipOn else GitText.chip,
                color = if (on) colors.foreground else colors.mutedForeground,
                maxLines = 1,
            )
            if (count != null) Text(count, style = GitText.count, color = colors.mutedForeground, maxLines = 1)
        }
    }
}
