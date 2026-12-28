package dev.usetroupe.android.feature.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.RaisedCard
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow
import dev.usetroupe.android.core.design.troupeShadow

/**
 * A page of Settings: the ground, the header, then rows that scroll. It keeps clear of the system bars
 * and the keyboard, and is at most 640dp wide.
 *
 * @param actions one or two `HeaderAction` at the end of the header
 * @param footer stays under the part that scrolls, for the button of a form
 */
@Composable
fun SettingsPageFrame(
    title: String,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    actions: @Composable RowScope.() -> Unit = {},
    footer: (@Composable () -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit,
) = Frame(title, onBack, modifier, actions, footer) { bottom ->
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).widthIn(max = PageWidth).padding(bottom = bottom), content = content)
}

/** [SettingsPageFrame] for a list that can be long. */
@Composable
fun SettingsListFrame(
    title: String,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    actions: @Composable RowScope.() -> Unit = {},
    content: LazyListScope.() -> Unit,
) = Frame(title, onBack, modifier, actions, footer = null) { bottom ->
    LazyColumn(Modifier.fillMaxSize().widthIn(max = PageWidth), contentPadding = PaddingValues(bottom = bottom), content = content)
}

private val PageWidth = 640.dp

@Composable
private fun Frame(
    title: String,
    onBack: () -> Unit,
    modifier: Modifier,
    actions: @Composable RowScope.() -> Unit,
    footer: (@Composable () -> Unit)?,
    body: @Composable (bottom: Dp) -> Unit,
) {
    val below = WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom)
    Column(
        modifier
            .fillMaxSize()
            .background(TroupeTheme.colors.background)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top)),
    ) {
        PageHeader(title, onBack = onBack, actions = actions)
        Box(Modifier.weight(1f).fillMaxWidth()) { body(24.dp + if (footer == null) below.asPaddingValues().calculateBottomPadding() else 0.dp) }
        if (footer != null) Box(Modifier.fillMaxWidth().windowInsetsPadding(below)) { footer() }
    }
}

/** The lamp's colour. Any state but online also needs its word beside it. */
@Composable
internal fun lampColor(status: ComputerStatus): Color {
    val colors = TroupeTheme.colors
    return when (status) {
        ComputerStatus.Online -> colors.connection
        ComputerStatus.NeedsYou -> colors.warning
        ComputerStatus.Connecting, ComputerStatus.Offline -> colors.mutedForeground.copy(alpha = 0.6f)
    }
}

/** The lead of a page about the computer: its lamp and name, then what the page is for. */
@Composable
fun ComputerLead(computer: SettingsComputer, text: String? = null, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val lamp = lampColor(computer.status)
    Text(
        buildAnnotatedString {
            appendInlineContent(LAMP, " ")
            withStyle(SpanStyle(color = colors.secondaryForeground, fontWeight = FontWeight.Medium)) { append(computer.name) }
            if (computer.status != ComputerStatus.Online) append(" · ${computer.status.word}")
            if (text != null) append("  $text")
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

/** Says once why nothing on the page can be changed. Draws nothing when [watch] is null. */
@Composable
fun WatchOnlyCard(watch: WatchOnly?, onAsk: () -> Unit) {
    if (watch == null) return
    RaisedCard(
        Modifier.padding(top = 4.dp, bottom = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
        shape = RoundedCornerShape(18.dp),
        padding = PaddingValues(start = TroupeLayout.RaisedInset, top = 8.dp, end = 10.dp, bottom = 8.dp),
    ) {
        val ask = @Composable {
            if (watch.ask != null) TroupeButton(watch.ask, onAsk, size = TroupeButtonSize.PhoneSmall, variant = TroupeButtonVariant.Secondary)
        }
        val large = LocalDensity.current.fontScale >= 1.5f
        Row(
            Modifier.fillMaxWidth().heightIn(min = 36.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(TroupeIcons.Eye, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(18.dp))
            Column(Modifier.weight(1f)) {
                Text(watch.line, style = TroupeTheme.typography.listSecond, color = TroupeTheme.colors.foreground)
                watch.code?.let { Text(it, style = TroupeTheme.typography.sheetHeading, color = TroupeTheme.colors.foreground) }
            }
            if (!large) ask()
        }
        if (large) Box(Modifier.padding(top = 8.dp)) { ask() }
    }
}

/** Plain `http://` on the own network, a choice of this phone for every computer. */
@Composable
fun AllowPlainLanRow(allowed: Boolean, onChange: (Boolean) -> Unit, icon: ImageVector? = null) =
    SheetSwitchRow(SettingsCopy.ALLOW_CLEARTEXT, allowed, onChange, subtitle = SettingsCopy.ALLOW_CLEARTEXT_DETAIL, icon = icon)

/** The person as two letters in a 40dp circle. */
@Composable
internal fun PersonMark(initials: String) {
    Box(
        Modifier.size(40.dp).troupeShadow(TroupeTheme.shadows.control, TroupeRadii.Full, fill = TroupeTheme.colors.muted),
        contentAlignment = Alignment.Center,
    ) {
        MarkText(initials, TroupeTheme.typography.listTitle, TroupeTheme.colors.foreground)
    }
}

/**
 * Letters that stand for a name beside them. They grow with the text only as far as their mark
 * holds them, and a screen reader skips them.
 */
@Composable
internal fun MarkText(letters: String, style: TextStyle, color: Color) {
    val density = LocalDensity.current
    CompositionLocalProvider(LocalDensity provides Density(density.density, density.fontScale.coerceAtMost(1.2f))) {
        Text(
            letters,
            style = style.copy(fontWeight = FontWeight.SemiBold),
            color = color,
            maxLines = 1,
            softWrap = false,
            modifier = Modifier.clearAndSetSemantics {},
        )
    }
}

/** The body of a sheet that holds a form: its fields start 20dp from the side. */
internal val FormSheetPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 4.dp)

/**
 * A text field of a form: at least 44dp, 16/24 text, a border.
 *
 * @param secret a pasted code or address: the keyboard neither corrects nor remembers it
 */
@Composable
internal fun SettingsField(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    placeholder: String? = null,
    enabled: Boolean = true,
    singleLine: Boolean = true,
    secret: Boolean = false,
    onSubmit: (() -> Unit)? = null,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    BasicTextField(
        value = value,
        onValueChange = onValueChange,
        enabled = enabled,
        singleLine = singleLine,
        minLines = if (singleLine) 1 else 4,
        textStyle = type.field.copy(color = colors.foreground),
        cursorBrush = SolidColor(colors.foreground),
        keyboardOptions = KeyboardOptions(
            capitalization = if (secret) KeyboardCapitalization.None else KeyboardCapitalization.Sentences,
            autoCorrectEnabled = if (secret) false else null,
            keyboardType = if (secret) KeyboardType.Password else KeyboardType.Text,
            imeAction = if (singleLine) ImeAction.Done else ImeAction.Default,
        ),
        keyboardActions = KeyboardActions(onDone = { onSubmit?.invoke() }),
        modifier = Modifier.fillMaxWidth().semantics { contentDescription = label },
        decorationBox = { inner ->
            Box(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = 44.dp)
                    .background(colors.background, TroupeRadii.LgShape)
                    .border(TroupeHairline.Regular, colors.fieldBorder, TroupeRadii.LgShape)
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                contentAlignment = Alignment.TopStart,
            ) {
                if (value.isEmpty() && placeholder != null) Text(placeholder, style = type.field, color = colors.mutedForeground)
                inner()
            }
        },
    )
}
