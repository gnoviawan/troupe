package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import androidx.compose.ui.unit.min
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.troupeShadow

/**
 * Local primitives for the hosts unit. The ones the rest of the app will also need are listed as
 * follow-ups to move into `:core:design` (see the unit report): `Lamp`, `Tag`, `SettingsGroup`,
 * `SettingsCard`, `SettingsNotice`, `HostsTextField` and the auth-gate screen root.
 */

/** `parts.tsx:9-26`: a 6dp status dot, a 9dp spinner, or nothing. */
@Composable
fun Lamp(lamp: HostLamp, modifier: Modifier = Modifier, size: Dp = 6.dp) {
    val colors = TroupeTheme.colors
    when (lamp) {
        HostLamp.Connection -> Dot(colors.connection, modifier, size)
        HostLamp.Warning -> Dot(colors.warning, modifier, size)
        HostLamp.Success -> Dot(colors.success, modifier, size)
        HostLamp.Muted -> Dot(colors.mutedForeground.copy(alpha = 0.5f), modifier, size)
        HostLamp.Spinner -> TroupeSpinner(modifier = modifier, size = size + 3.dp)
        HostLamp.None -> Spacer(modifier.size(size))
    }
}

@Composable
private fun Dot(color: Color, modifier: Modifier, size: Dp) {
    Box(modifier.size(size).background(color, CircleShape))
}

/** `parts.tsx:29-35`: the quiet neutral tag ("This computer", "This window"). */
@Composable
fun Tag(text: String, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Box(
        modifier
            .clip(TroupeRadii.MdShape)
            .background(colors.foreground.copy(alpha = 0.08f))
            .padding(horizontal = 6.dp, vertical = 2.dp),
    ) {
        Text(
            text = text,
            style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium),
            color = colors.foreground,
            maxLines = 1,
        )
    }
}

/** `StatusWord.tsx`: a lamp and one word; only a problem takes a colour. */
@Composable
fun StatusWord(text: String, lamp: HostLamp, modifier: Modifier = Modifier, warning: Boolean = false) {
    val colors = TroupeTheme.colors
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
        Lamp(lamp)
        Text(
            text = text,
            style = TroupeTheme.typography.caption,
            color = if (warning) colors.warning else colors.mutedForeground,
            maxLines = 1,
        )
    }
}

/** `SettingsGroup.tsx:56-76`: a label row (28dp), an optional description, then the body. */
@Composable
fun SettingsGroup(
    title: String,
    modifier: Modifier = Modifier,
    meta: String? = null,
    description: String? = null,
    footnote: String? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Row(Modifier.fillMaxWidth().heightIn(min = 28.dp), verticalAlignment = Alignment.Bottom) {
            Text(
                text = title,
                style = type.row.copy(fontWeight = FontWeight.Medium),
                color = colors.foreground,
                modifier = Modifier.weight(1f).semantics { heading() },
            )
            if (meta != null) {
                Text(meta, style = type.numeric, color = colors.mutedForeground, maxLines = 1)
            }
        }
        if (description != null) {
            Text(description, style = type.caption, color = colors.mutedForeground)
        }
        Column(verticalArrangement = Arrangement.spacedBy(12.dp), content = content)
        if (footnote != null) {
            Text(footnote, style = type.caption, color = colors.mutedForeground)
        }
    }
}

/** `SettingsGroup.tsx:123-137`: `rounded-lg bg-card shadow-control`, rows split by 0.5dp lines. */
@Composable
fun SettingsCard(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        modifier
            .fillMaxWidth()
            .troupeShadow(TroupeTheme.shadows.control, TroupeRadii.LgShape, fill = colors.card)
            .clip(TroupeRadii.LgShape),
        content = content,
    )
}

/** `SettingsNotice.tsx:7-37`: a bordered tinted notice with a leading warning glyph. */
enum class NoticeTone { Warning, Danger }

@Composable
fun SettingsNotice(text: String, tone: NoticeTone, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val ink = if (tone == NoticeTone.Warning) colors.warning else colors.destructive
    Row(
        modifier
            .fillMaxWidth()
            .clip(TroupeRadii.LgShape)
            .border(TroupeHairline.Regular, ink.copy(alpha = 0.2f), TroupeRadii.LgShape)
            .background(ink.copy(alpha = 0.1f))
            .padding(horizontal = 12.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Icon(TroupeIcons.AlertTriangle, contentDescription = null, tint = ink, modifier = Modifier.size(16.dp))
        Text(text, style = TroupeTheme.typography.caption, color = colors.secondaryForeground)
    }
}

/** A destructive inline form error, 15/24 (`text-sm text-destructive`). */
@Composable
fun FormError(text: String, modifier: Modifier = Modifier) {
    Text(
        text = text,
        style = TroupeTheme.typography.body,
        color = TroupeTheme.colors.destructive,
        modifier = modifier.fillMaxWidth(),
    )
}

/**
 * `Input` on a coarse pointer (`components/ui/input.tsx:12`): 44dp tall, 8dp radius, 12dp side
 * padding, 1dp `field-border`, 16/24 text, muted placeholder.
 */
@Composable
fun HostsTextField(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    placeholder: String? = null,
    enabled: Boolean = true,
    singleLine: Boolean = true,
    password: Boolean = false,
    keyboardType: KeyboardType = KeyboardType.Text,
    imeAction: ImeAction = ImeAction.Done,
    onSubmit: (() -> Unit)? = null,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val shape = TroupeRadii.LgShape
    BasicTextField(
        value = value,
        onValueChange = onValueChange,
        modifier = modifier.fillMaxWidth(),
        enabled = enabled,
        singleLine = singleLine,
        textStyle = type.field.copy(color = colors.foreground),
        cursorBrush = SolidColor(colors.foreground),
        keyboardOptions = KeyboardOptions(
            keyboardType = keyboardType,
            imeAction = imeAction,
            autoCorrectEnabled = false,
        ),
        keyboardActions = KeyboardActions(onDone = { onSubmit?.invoke() }, onGo = { onSubmit?.invoke() }),
        visualTransformation = if (password) PasswordVisualTransformation() else VisualTransformation.None,
        decorationBox = { inner ->
            Box(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = 44.dp)
                    .clip(shape)
                    .background(colors.background)
                    .border(TroupeHairline.Regular, colors.fieldBorder, shape)
                    .padding(horizontal = 12.dp, vertical = 10.dp)
                    .semantics { contentDescription = label },
                contentAlignment = Alignment.CenterStart,
            ) {
                if (value.isEmpty() && placeholder != null) {
                    Text(placeholder, style = type.field, color = colors.mutedForeground, maxLines = 1)
                }
                inner()
            }
        },
    )
}

/**
 * The auth-gate root (`WebTokenGateScreen.tsx:162-163`, `DevicePendingScreen.tsx:32-34`,
 * `RemotePolicyOffScreen.tsx:28-30`): full screen, 24dp sides, top and bottom `max(24dp, inset)`,
 * content vertically centred and scrollable, 364dp wide on a 412dp phone.
 */
@Composable
fun HostsCenteredScreen(
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    val insets = WindowInsets.safeDrawing.asPaddingValues()
    val top = max(24.dp, insets.calculateTopPadding())
    val bottom = max(24.dp, insets.calculateBottomPadding())
    Box(
        modifier
            .fillMaxSize()
            .background(TroupeTheme.colors.background)
            .padding(horizontal = 24.dp),
    ) {
        Column(
            Modifier
                .align(Alignment.Center)
                .fillMaxWidth()
                .widthIn(max = 384.dp)
                .verticalScroll(rememberScrollState())
                .padding(top = top, bottom = bottom),
            content = content,
        )
    }
}

/** A phone screen with a 56dp header (`MobileShellHeader` height) and a scrolling body. */
@Composable
fun HostsScreenScaffold(
    title: String,
    modifier: Modifier = Modifier,
    onBack: (() -> Unit)? = null,
    backLabel: String = HostsCopy.BACK_LABEL,
    trailing: (@Composable RowScope.() -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = TroupeTheme.colors
    Column(modifier.fillMaxSize().background(colors.background)) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 56.dp)
                .hairlineBottom(colors.border.copy(alpha = 0.6f))
                .padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            if (onBack != null) {
                TroupeIconButton(
                    icon = TroupeIcons.ArrowLeft,
                    contentDescription = backLabel,
                    onClick = onBack,
                    iconSize = 20.dp,
                    tint = colors.foreground,
                )
            } else {
                Spacer(Modifier.width(8.dp))
            }
            Text(
                text = title,
                style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium),
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            trailing?.invoke(this)
        }
        Column(Modifier.fillMaxWidth().weight(1f).verticalScroll(rememberScrollState()), content = content)
    }
}

/** The PWA's card for a gate (`WebTokenGateScreen.tsx:164`): border, card fill, 16dp padding. */
@Composable
fun GateCard(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        modifier
            .fillMaxWidth()
            .clip(TroupeRadii.LgShape)
            .background(colors.card)
            .border(TroupeHairline.Regular, colors.border, TroupeRadii.LgShape)
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
        content = content,
    )
}

/** A full-width touch-floor button above the PWA's 40dp (`pointer-coarse:h-11`). */
@Composable
fun GateButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    variant: TroupeButtonVariant = TroupeButtonVariant.Primary,
    enabled: Boolean = true,
    busy: Boolean = false,
    leadingIcon: androidx.compose.ui.graphics.vector.ImageVector? = null,
) {
    TroupeButton(
        onClick = onClick,
        modifier = modifier.fillMaxWidth(),
        variant = variant,
        size = TroupeButtonSize.Touch,
        enabled = enabled,
    ) {
        if (busy) {
            TroupeSpinner(size = 16.dp, tint = androidx.compose.material3.LocalContentColor.current)
            Spacer(Modifier.width(8.dp))
        }
        if (leadingIcon != null) {
            androidx.compose.material3.Icon(
                imageVector = leadingIcon,
                contentDescription = null,
                tint = androidx.compose.material3.LocalContentColor.current,
                modifier = Modifier.size(16.dp),
            )
            Spacer(Modifier.width(8.dp))
        }
        Text(text, style = TroupeTheme.typography.button, color = androidx.compose.material3.LocalContentColor.current, maxLines = 1)
    }
}

/** `WebTokenGateScreen.tsx:221-225`: the 0.5dp "or" divider. */
@Composable
fun OrDivider(modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(Modifier.weight(1f).height(TroupeHairline.Thin).background(colors.border))
        Text(HostsCopy.OR, style = TroupeTheme.typography.caption, color = colors.mutedForeground)
        Box(Modifier.weight(1f).height(TroupeHairline.Thin).background(colors.border))
    }
}

/** A pressable full-width row with no chrome (list rows, footer rows). */
@Composable
fun QuietRow(
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    onClick: () -> Unit,
    content: @Composable RowScope.() -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = TroupeTouch.Floor)
            .clip(TroupeRadii.LgShape)
            .clickable(
                interactionSource = interaction,
                indication = null,
                enabled = enabled,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        content = content,
    )
}

/** `OfflineHostChats.tsx:183-199`: title and preview fade at the end instead of ellipsizing. */
@Composable
fun FadingLine(
    text: String,
    color: Color,
    modifier: Modifier = Modifier,
    style: androidx.compose.ui.text.TextStyle = TroupeTheme.typography.caption,
    weight: FontWeight? = null,
) {
    Text(
        text = text,
        style = if (weight != null) style.copy(fontWeight = weight) else style,
        color = color,
        maxLines = 1,
        softWrap = false,
        overflow = TextOverflow.Clip,
        modifier = modifier.fillMaxWidth().fadeEnd(),
    )
}

/** A hairline above a row inside a [SettingsCard]. */
fun Modifier.cardDivider(color: Color): Modifier = hairlineTop(color, TroupeHairline.Thin)

internal val ScreenContentPadding = PaddingValues(horizontal = 16.dp, vertical = 16.dp)

internal fun clampWidth(width: Dp): Dp = min(width, 364.dp)
