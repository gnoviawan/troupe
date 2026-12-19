package dev.usetroupe.android.feature.chat.composer

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.State
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.Shader
import androidx.compose.ui.graphics.ShaderBrush
import androidx.compose.ui.graphics.SweepGradientShader
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.graphics.vector.group
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeShadow
import dev.usetroupe.android.core.design.AgentLogo
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.pressScale
import dev.usetroupe.android.core.design.troupeShadow

/** The phone composer card, radius 20 (`chat-layout.ts:167-168`). */
internal val ComposerCardShape = RoundedCornerShape(20.dp)

/** Toolbar controls: 36dp, radius 10 (`ComposerAddSheet.tsx:165`, `ComposerSendButton.tsx:43-47`). */
internal val ControlShape = RoundedCornerShape(10.dp)

/** The launcher's side gutter: 16dp, or the side safe area when it is wider. */
internal val LauncherGutter = 16.dp

/**
 * The chat composer's side gutter: 12dp, or the side safe area when it is wider. `ChatInputBar`
 * puts `pl-[max(0.75rem,…)]` after `COMPOSER_PHONE_GUTTER_X`, so the 12dp wins on the phone.
 */
internal val ChatGutter = 12.dp

/**
 * The composer root's padding: [top], max([gutter], side insets), and 16dp above whichever of the
 * keyboard and the navigation bar is taller (their union, never the sum).
 */
@Composable
internal fun composerRootPadding(gutter: Dp, top: Dp = 12.dp): PaddingValues {
    val dir = LocalLayoutDirection.current
    val sides = WindowInsets.displayCutout.union(WindowInsets.navigationBars).asPaddingValues()
    val bottom = WindowInsets.ime.union(WindowInsets.navigationBars).asPaddingValues().calculateBottomPadding()
    return PaddingValues(
        start = max(gutter, sides.calculateStartPadding(dir)),
        end = max(gutter, sides.calculateEndPadding(dir)),
        top = top,
        bottom = 16.dp + bottom,
    )
}

/** Button chrome used inside the composer, sized per call site. */
internal enum class ComposerButtonStyle { Primary, Secondary, Ghost, Quiet }

/**
 * A composer button: [height], [shape], [padding] at the call site, 15/24 medium label, 8dp
 * icon gap, the 0.97 press squeeze on filled styles. Primary is `bg-primary-fill` with the emboss
 * (muted when disabled); Secondary is `control-fill` with `shadow-control`; Ghost fills
 * `secondary` while pressed; Quiet is a muted text action that fills `foreground` at 6%.
 */
@Composable
internal fun ComposerButton(
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    style: ComposerButtonStyle = ComposerButtonStyle.Primary,
    height: Dp = 44.dp,
    horizontalPadding: Dp = 12.dp,
    shape: Shape = TroupeRadii.LgShape,
    enabled: Boolean = true,
    fill: Color? = null,
    contentColor: Color? = null,
    contentDescription: String? = null,
    content: @Composable RowScope.() -> Unit,
) {
    val colors = TroupeTheme.colors
    val shadows = TroupeTheme.shadows
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val target: Color
    val ink: Color
    var shadow = TroupeShadow.None
    var disabledAlpha = 1f
    when (style) {
        ComposerButtonStyle.Primary -> {
            target = when {
                !enabled -> colors.muted
                pressed -> colors.primaryFillActive
                else -> colors.primaryFill
            }
            ink = if (enabled) colors.primaryForeground else colors.disabledForeground
            if (enabled) shadow = shadows.emboss
        }
        ComposerButtonStyle.Secondary -> {
            target = fill ?: colors.controlFill
            ink = contentColor ?: colors.foreground
            shadow = shadows.control
            disabledAlpha = 0.6f
        }
        ComposerButtonStyle.Ghost -> {
            target = if (pressed && enabled) colors.secondary else Color.Transparent
            ink = contentColor ?: colors.foreground
            disabledAlpha = 0.5f
        }
        ComposerButtonStyle.Quiet -> {
            target = if (pressed && enabled) colors.foreground.copy(alpha = 0.06f) else Color.Transparent
            ink = contentColor ?: colors.mutedForeground
            disabledAlpha = 0.5f
        }
    }
    val bg by animateColorAsState(target, tween(TroupeDurations.PRESS, easing = TroupeEasing.Out), label = "composer-button")
    val scales = style == ComposerButtonStyle.Primary || style == ComposerButtonStyle.Secondary
    Row(
        modifier
            .then(if (scales) Modifier.pressScale(interaction, enabled) else Modifier)
            .alpha(if (enabled) 1f else disabledAlpha)
            .troupeShadow(shadow, shape, fill = bg)
            .clickable(interactionSource = interaction, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .then(if (contentDescription != null) Modifier.semantics { this.contentDescription = contentDescription } else Modifier)
            .height(height)
            .padding(horizontal = horizontalPadding),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CompositionLocalProvider(LocalContentColor provides ink, LocalTextStyle provides TroupeTheme.typography.button) {
            content()
        }
    }
}

/** A button label that never wraps. */
@Composable
internal fun ButtonLabel(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = LocalTextStyle.current,
        color = LocalContentColor.current,
        maxLines = 1,
        overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
        modifier = modifier,
    )
}

/**
 * A 36dp radius-10 ghost control (the toolbar's `+`): muted glyph, pressed fill `foreground` at
 * 6%. Compose widens the hit area to 48dp without growing the layout.
 */
@Composable
internal fun ToolbarIconButton(
    icon: ImageVector,
    contentDescription: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    iconSize: Dp = 20.dp,
    enabled: Boolean = true,
) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val bg by animateColorAsState(
        if (pressed) colors.foreground.copy(alpha = 0.06f) else colors.foreground.copy(alpha = 0f),
        tween(TroupeDurations.QUICK, easing = TroupeEasing.Out),
        label = "toolbar-icon",
    )
    Box(
        modifier
            .size(36.dp)
            .background(bg, ControlShape)
            .clickable(interactionSource = interaction, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { this.contentDescription = contentDescription },
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, tint = if (enabled) colors.mutedForeground else colors.disabledForeground, modifier = Modifier.size(iconSize))
    }
}

/** A small round icon action (dismiss, clear queue): [box] visual size, a 48dp hit area. */
@Composable
internal fun SmallIconAction(
    icon: ImageVector,
    contentDescription: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    box: Dp = 22.dp,
    iconSize: Dp = 14.dp,
    tint: Color = TroupeTheme.colors.mutedForeground,
    enabled: Boolean = true,
) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Box(
        modifier
            .size(box)
            .background(if (pressed) colors.foreground.copy(alpha = 0.08f) else Color.Transparent, TroupeRadii.MdShape)
            .clickable(interactionSource = interaction, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { this.contentDescription = contentDescription },
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(iconSize))
    }
}

/**
 * The pill's agent glyph (`AgentGlyph.tsx:24-67`): the agent's [logo], else the `Bot` fallback, in
 * `foreground` at 80% unless the logo carries its own colours.
 */
@Composable
internal fun AgentGlyph(
    logo: AgentLogoSpec? = null,
    modifier: Modifier = Modifier,
    size: Dp = 14.dp,
    tint: Color = TroupeTheme.colors.foreground.copy(alpha = 0.8f),
) {
    val bot = @Composable { Icon(TroupeIcons.Bot, contentDescription = null, tint = tint, modifier = modifier.size(size)) }
    if (logo == null) bot() else AgentLogo(logo, size, modifier, tint, placeholder = bot)
}

/**
 * A sheet row's agent glyph (`EntryGlyph`, `pickers.tsx:411-470`): the agent's [logo] at 16dp,
 * else the first letter, uppercase, semibold, on `foreground` at 10% in a radius-4 tile.
 */
@Composable
internal fun EntryGlyph(name: String, logo: AgentLogoSpec?, modifier: Modifier = Modifier, size: Dp = 16.dp) {
    if (logo == null) {
        LetterGlyph(name, modifier, size)
        return
    }
    AgentLogo(logo, size, modifier) { LetterGlyph(name, modifier, size) }
}

@Composable
private fun LetterGlyph(name: String, modifier: Modifier, size: Dp) {
    val colors = TroupeTheme.colors
    Box(
        modifier.size(size).background(colors.foreground.copy(alpha = 0.10f), TroupeRadii.SmShape),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            name.trim().firstOrNull()?.uppercase() ?: "?",
            color = colors.foreground,
            fontSize = 10.sp,
            lineHeight = 12.sp,
            fontWeight = FontWeight.SemiBold,
            style = TroupeTheme.typography.caption,
        )
    }
}

/** The risk of a permission mode (`mode-menu.tsx:34-47`). */
internal enum class ModeRisk { Ask, Act, Danger, Other }

internal fun modeRisk(modeId: String?): ModeRisk = when (modeId) {
    "default", "plan", "ask", "read-only" -> ModeRisk.Ask
    "acceptEdits", "auto", "agent", "workspace-write" -> ModeRisk.Act
    "bypassPermissions", "agent-full-access" -> ModeRisk.Danger
    else -> ModeRisk.Other
}

/** Mode icons by id; unknown modes get `Bot`. */
internal fun modeIcon(modeId: String?): ImageVector = when (modeId) {
    "default" -> TroupeIcons.Hand
    "plan" -> TroupeIcons.Maps
    "ask" -> TroupeIcons.MessageQuestion
    "read-only" -> TroupeIcons.Eye
    "acceptEdits" -> TroupeIcons.FileEdit
    "auto" -> TroupeIcons.Sparkles
    "agent" -> TroupeIcons.Bot
    "workspace-write" -> TroupeIcons.FolderEdit
    "bypassPermissions", "agent-full-access" -> TroupeIcons.ShieldAlert
    else -> TroupeIcons.Bot
}

/** The default mode reads `Ask first`; others keep the agent's name (`mode-menu.tsx:70-71`). */
fun modeChipLabel(modeId: String?, name: String): String = if (modeId == "default") "Ask first" else name

/**
 * The iOS switch of a sheet row (`Switch size="ios"`): a 51x31 track, a 23dp thumb travelling
 * 22dp, the switch track and thumb tokens. Follow-up: move to `:core:design` as `SheetSwitchRow`.
 */
@Composable
internal fun IosSwitch(checked: Boolean, modifier: Modifier = Modifier, enabled: Boolean = true) {
    val colors = TroupeTheme.colors
    val reduced = TroupeTheme.reducedMotion
    val track = when {
        !enabled && checked -> colors.switchTrackOnDisabled
        !enabled -> colors.switchTrackOffDisabled
        checked -> colors.switchTrackOn
        else -> colors.switchTrackOff
    }
    val thumb = when {
        !enabled && checked -> colors.switchThumbOnDisabled
        !enabled -> colors.switchThumbOffDisabled
        checked -> colors.switchThumbOn
        else -> colors.switchThumbOff
    }
    val x by animateDpAsState(
        if (checked) 26.dp else 4.dp,
        tween(if (reduced) 0 else TroupeDurations.FAST, easing = TroupeEasing.Out),
        label = "switch-thumb",
    )
    Box(modifier.size(51.dp, 31.dp).background(track, TroupeRadii.Full)) {
        Box(
            Modifier
                .offset(x = x, y = 4.dp)
                .size(23.dp)
                .troupeShadow(TroupeTheme.shadows.control, TroupeRadii.Full, fill = thumb),
        )
    }
}

/** Switch semantics for a row that toggles. */
internal fun Modifier.switchSemantics(checked: Boolean, label: String): Modifier = semantics {
    role = Role.Switch
    contentDescription = label
    toggleableState = ToggleableState(checked)
    stateDescription = if (checked) "On" else "Off"
}

/**
 * The busy "beam": a mono highlight that runs round the radius-20 card (`ComposerBeamShell.tsx`,
 * `BorderBeam` size md, mono). Null (no beam) when idle or under reduced motion.
 */
@Composable
internal fun rememberBeamAngle(active: Boolean): State<Float>? {
    if (!active || TroupeTheme.reducedMotion) return null
    val spin = rememberInfiniteTransition(label = "beam")
    return spin.animateFloat(0f, 360f, infiniteRepeatable(tween(BEAM_PERIOD_MS, easing = LinearEasing)), label = "beam-angle")
}

/** Strokes the beam round the card edge, its sweep turned by [angle] degrees. */
internal fun Modifier.borderBeam(angle: State<Float>?, ink: Color, cornerRadius: Dp = 20.dp): Modifier {
    if (angle == null) return this
    return this.drawWithContent {
        drawContent()
        val stroke = 1.5.dp.toPx()
        val cx = size.width / 2f
        val cy = size.height / 2f
        val turn = angle.value
        val brush = object : ShaderBrush() {
            override fun createShader(size: Size): Shader = SweepGradientShader(
                center = Offset(cx, cy),
                colors = listOf(Color.Transparent, Color.Transparent, ink.copy(alpha = 0.55f), ink.copy(alpha = 0.9f), Color.Transparent),
                colorStops = listOf(0f, 0.70f, 0.88f, 0.94f, 1f),
            ).apply { setLocalMatrix(android.graphics.Matrix().apply { setRotate(turn, cx, cy) }) }
        }
        val r = cornerRadius.toPx()
        drawRoundRect(
            brush = brush,
            topLeft = Offset(stroke / 2f, stroke / 2f),
            size = Size(size.width - stroke, size.height - stroke),
            cornerRadius = CornerRadius(r, r),
            style = Stroke(stroke),
        )
    }
}

private const val BEAM_PERIOD_MS = 4000

/** The Troupe mark (`TermulMark.tsx`), drawn in [tint] at [size] (`text-secondary-foreground`). */
@Composable
internal fun TroupeMark(modifier: Modifier = Modifier, size: Dp = 56.dp, tint: Color = TroupeTheme.colors.secondaryForeground) {
    Image(
        imageVector = TroupeMarkVector,
        contentDescription = "Troupe",
        contentScale = ContentScale.Fit,
        colorFilter = ColorFilter.tint(tint),
        modifier = modifier.size(size),
    )
}

private val TroupeMarkVector: ImageVector by lazy {
    ImageVector.Builder(
        name = "TroupeMark",
        defaultWidth = 56.dp,
        defaultHeight = (56f * 507f / 569f).dp,
        viewportWidth = 569f,
        viewportHeight = 507f,
    ).apply {
        group(translationX = -446.039965f, translationY = -826.589138f) {
            group(scaleX = 2.924821f, scaleY = 2.924821f, translationX = 37.282287f, translationY = 448.301549f) {
                group(translationX = -26.278515f) {
                    addPath(
                        pathData = addPathNodes(MARK_RIGHT),
                        pathFillType = PathFillType.EvenOdd,
                        fill = SolidColor(Color.Black),
                    )
                }
                addPath(
                    pathData = addPathNodes(MARK_LEFT),
                    pathFillType = PathFillType.EvenOdd,
                    fill = SolidColor(Color.Black),
                )
            }
        }
    }.build()
}

private const val MARK_RIGHT =
    "M272.622,302.62L251.873,302.62C254.474,302.62 256.699,300.753 257.148,298.192L288.639,157.389L248.668,157.389" +
        "L216.975,296.321C216.918,296.642 216.89,296.96 216.89,297.273C216.89,296.96 216.918,296.642 216.975,296.321" +
        "L248.668,157.389L354.887,157.389C358.216,157.389 360.739,160.394 360.163,163.673L353.504,201.53" +
        "C353.053,204.091 350.829,205.959 348.228,205.959L300.845,205.959L277.898,298.192C277.448,300.753 275.223,302.62 272.622,302.62Z"

private const val MARK_LEFT =
    "M146.496,133.765L139.837,171.622C139.261,174.901 141.784,177.907 145.113,177.907L190.062,177.907L167.442,268.284" +
        "C166.865,271.563 169.388,274.568 172.717,274.568L223.11,274.568C225.71,274.568 227.935,272.701 228.385,270.14" +
        "L258.769,135.621C259.346,132.342 256.824,129.337 253.494,129.337L151.772,129.337C149.171,129.337 146.947,131.204 146.496,133.765Z"
