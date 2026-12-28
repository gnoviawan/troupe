package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme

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

/** The field of a phone page: 48dp tall on `muted`, 14dp corners, 16/24 text. */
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
    trailing: (@Composable () -> Unit)? = null,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val shape = RoundedCornerShape(14.dp)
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
            Row(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = 48.dp)
                    .background(colors.muted, shape)
                    .padding(start = 14.dp, end = if (trailing != null) 2.dp else 14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    Modifier
                        .weight(1f)
                        .padding(vertical = 10.dp)
                        .semantics { contentDescription = label },
                    contentAlignment = Alignment.CenterStart,
                ) {
                    if (value.isEmpty() && placeholder != null) {
                        Text(placeholder, style = type.field, color = colors.mutedForeground, maxLines = 1)
                    }
                    inner()
                }
                trailing?.invoke()
            }
        },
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
        size = TroupeButtonSize.Phone,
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
