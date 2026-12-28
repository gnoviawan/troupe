package dev.usetroupe.android.feature.settings.connectors

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.password
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.RaisedCard
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.largeText
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.delay

/** The sides of a form: its fields start 20dp from the edge, their labels 8dp further in. */
internal val FormSides = PaddingValues(horizontal = 20.dp)

private val LONG_WAIT = 4.seconds

/** A list on its way: a spinner that is read out as [spoken], and after a while [waits], for whom. */
@Composable
internal fun Coming(spoken: String, waits: String) {
    var long by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        delay(LONG_WAIT)
        long = true
    }
    Column {
        TroupeSpinner(
            Modifier.padding(start = LocalTextEdge.current, top = 12.dp, bottom = 6.dp).semantics {
                contentDescription = spoken
                liveRegion = LiveRegionMode.Polite
            },
        )
        if (long) RowNote(waits, Modifier.semantics { liveRegion = LiveRegionMode.Polite })
    }
}

/** What is wrong with a connector and the button that repairs it. */
@Composable
internal fun StateCard(icon: ImageVector, tint: Color, text: String, modifier: Modifier = Modifier, button: (@Composable () -> Unit)? = null) {
    val large = largeText()
    RaisedCard(
        modifier.padding(top = 4.dp, bottom = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
        shape = RoundedCornerShape(18.dp),
        padding = PaddingValues(start = TroupeLayout.RaisedInset, top = 8.dp, end = 10.dp, bottom = 8.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 36.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(18.dp))
            Text(text, style = TroupeTheme.typography.listSecond, color = TroupeTheme.colors.foreground, modifier = Modifier.weight(1f))
            if (!large) button?.invoke()
        }
        if (large && button != null) Box(Modifier.padding(top = 8.dp)) { button() }
    }
}

/**
 * One field of a form with its name over it and what to know, or what is wrong, under it.
 *
 * @param secret what is typed shows as dots, and the keyboard neither corrects nor remembers it
 * @param coversKey what stands after a "?" shows as dots while nobody types here ([keyCovered])
 */
@Composable
internal fun ConnectorField(
    label: String,
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    placeholder: String? = null,
    icon: ImageVector? = null,
    help: String? = null,
    problem: String? = null,
    enabled: Boolean = true,
    secret: Boolean = false,
    coversKey: Boolean = false,
    keyboard: KeyboardType = KeyboardType.Text,
    onDone: (() -> Unit)? = null,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    var typing by remember { mutableStateOf(false) }
    // The picture in the list of recent apps is made when the window has lost the focus.
    val covered = coversKey && !(typing && LocalWindowInfo.current.isWindowFocused)
    Column(modifier.fillMaxWidth()) {
        FieldLabel(label, Modifier.clearAndSetSemantics {})
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            enabled = enabled,
            singleLine = true,
            textStyle = type.field.copy(color = if (enabled) colors.foreground else colors.disabledForeground),
            cursorBrush = SolidColor(colors.foreground),
            visualTransformation = when {
                secret -> PasswordVisualTransformation()
                covered -> KeyCovered
                else -> VisualTransformation.None
            },
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                keyboardType = if (secret) KeyboardType.Password else keyboard,
                imeAction = if (onDone == null) ImeAction.Next else ImeAction.Done,
            ),
            keyboardActions = KeyboardActions(onDone = { onDone?.invoke() }),
            modifier = Modifier.fillMaxWidth().onFocusChanged { typing = it.isFocused }.semantics {
                contentDescription = label
                if (secret) password()
                if (problem != null) error(problem)
            },
            decorationBox = { inner ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(min = 48.dp)
                        .background(colors.muted, RoundedCornerShape(14.dp))
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (icon != null) Icon(icon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
                    Box(Modifier.weight(1f)) {
                        if (value.isEmpty() && placeholder != null) Text(placeholder, style = type.field, color = colors.mutedForeground)
                        inner()
                    }
                }
            },
        )
        if (problem != null) FieldHelp(problem, colors.destructive, Modifier.semantics { liveRegion = LiveRegionMode.Polite })
        if (help != null) FieldHelp(help)
    }
}

/** [address] with dots for what stands after its "?": that can be a key. */
internal fun keyCovered(address: String): String {
    val from = address.indexOf('?') + 1
    return if (from == 0) address else address.take(from) + "•".repeat(address.length - from)
}

private val KeyCovered = VisualTransformation { TransformedText(AnnotatedString(keyCovered(it.text)), OffsetMapping.Identity) }

@Composable
internal fun FieldLabel(text: String, modifier: Modifier = Modifier) = Text(
    text,
    style = TroupeTheme.typography.listSecond.copy(fontWeight = FontWeight.Medium),
    color = TroupeTheme.colors.foreground,
    modifier = modifier.padding(start = 8.dp, end = 8.dp, top = 12.dp, bottom = 6.dp),
)

@Composable
internal fun FieldHelp(text: String, color: Color = TroupeTheme.colors.mutedForeground, modifier: Modifier = Modifier) = Text(
    text,
    style = TroupeTheme.typography.meta,
    color = color,
    modifier = modifier.padding(start = 8.dp, end = 8.dp, top = 6.dp),
)
