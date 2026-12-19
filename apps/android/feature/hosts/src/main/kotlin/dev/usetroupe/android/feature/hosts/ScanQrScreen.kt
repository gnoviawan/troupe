package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * The in-app scanner: camera preview with a framed finder, the permission rationale and every
 * refusal state.
 *
 * The camera itself sits behind [preview], a composable slot, so screenshots and tests draw a fake
 * surface; the decoder sits behind [QrScanner] in `CameraXQrScanner.kt`, so the default slot can be
 * replaced with a fake that emits codes. Nothing here talks to the host: a decoded string is one
 * [ScanQrEvent.CodeScanned] for the wiring to parse and open.
 */
@Composable
fun ScanQrScreen(
    state: ScanQrUiState,
    onEvent: (ScanQrEvent) -> Unit,
    modifier: Modifier = Modifier,
    preview: @Composable (Modifier, Boolean, (String) -> Unit) -> Unit = { m, torch, onCode ->
        CameraXScannerPreview(modifier = m, torchOn = torch, onCode = onCode)
    },
) {
    val colors = TroupeTheme.colors
    val granted = state.permission == CameraPermission.Granted
    Column(modifier.fillMaxSize().background(colors.background)) {
        Row(
            Modifier
                .fillMaxWidth()
                .height(56.dp)
                .padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            TroupeIconButton(
                icon = TroupeIcons.ArrowLeft,
                contentDescription = HostsCopy.BACK_LABEL,
                onClick = { onEvent(ScanQrEvent.Back) },
                iconSize = 20.dp,
            )
            Text(
                text = HostsCopy.SCAN_TITLE,
                style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium),
                color = colors.foreground,
                modifier = Modifier.weight(1f),
            )
            if (granted && state.torchAvailable) {
                TroupeIconButton(
                    icon = TroupeIcons.Zap,
                    contentDescription = HostsCopy.FLASHLIGHT,
                    onClick = { onEvent(ScanQrEvent.ToggleTorch) },
                    iconSize = 20.dp,
                    tint = if (state.torchOn) colors.warning else colors.foreground,
                )
            }
        }

        if (!granted) {
            PermissionPanel(state, onEvent)
        } else if (!state.cameraAvailable) {
            CameraUnavailablePanel(onEvent)
        } else {
            Box(Modifier.fillMaxSize()) {
                preview(Modifier.fillMaxSize(), state.torchOn) { raw -> onEvent(ScanQrEvent.CodeScanned(raw)) }
                FinderBrackets(
                    Modifier
                        .align(Alignment.Center)
                        .size(260.dp),
                )
                Column(
                    Modifier
                        .align(Alignment.BottomCenter)
                        .fillMaxWidth()
                        .padding(horizontal = 24.dp, vertical = 32.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    if (state.error != null) {
                        SettingsNotice(state.error, NoticeTone.Danger)
                    }
                    Text(
                        text = HostsCopy.SCAN_HINT,
                        style = TroupeTheme.typography.body,
                        color = colors.foreground,
                        textAlign = TextAlign.Center,
                    )
                    TroupeButton(
                        text = HostsCopy.SCAN_ENTER_CODE_INSTEAD,
                        onClick = { onEvent(ScanQrEvent.EnterCodeInstead) },
                        modifier = Modifier.fillMaxWidth(),
                        variant = TroupeButtonVariant.Secondary,
                        size = TroupeButtonSize.Touch,
                    )
                }
            }
        }
    }
}

@Composable
private fun PermissionPanel(state: ScanQrUiState, onEvent: (ScanQrEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val permanentlyDenied = state.permission == CameraPermission.PermanentlyDenied
    Box(Modifier.fillMaxSize().padding(horizontal = 24.dp), contentAlignment = Alignment.Center) {
        Column(
            Modifier.fillMaxWidth().widthIn(max = 384.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Box(
                Modifier.size(48.dp).clip(TroupeRadii.Full).background(colors.muted),
                contentAlignment = Alignment.Center,
            ) {
                Icon(TroupeIcons.Camera, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(24.dp))
            }
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(
                    text = HostsCopy.CAMERA_RATIONALE_TITLE,
                    style = TroupeTheme.typography.dialogTitle.copy(fontWeight = FontWeight.SemiBold),
                    color = colors.foreground,
                    textAlign = TextAlign.Center,
                )
                Text(
                    text = if (permanentlyDenied || state.permission == CameraPermission.Denied) {
                        HostsCopy.CAMERA_DENIED_BODY
                    } else {
                        HostsCopy.CAMERA_RATIONALE_BODY
                    },
                    style = TroupeTheme.typography.body,
                    color = colors.mutedForeground,
                    textAlign = TextAlign.Center,
                )
            }
            if (permanentlyDenied) {
                TroupeButton(
                    text = HostsCopy.CAMERA_OPEN_SETTINGS,
                    onClick = { onEvent(ScanQrEvent.OpenSettings) },
                    modifier = Modifier.fillMaxWidth(),
                    variant = TroupeButtonVariant.Primary,
                    size = TroupeButtonSize.Touch,
                )
            } else {
                TroupeButton(
                    text = HostsCopy.CAMERA_ALLOW,
                    onClick = { onEvent(ScanQrEvent.RequestPermission) },
                    modifier = Modifier.fillMaxWidth(),
                    variant = TroupeButtonVariant.Primary,
                    size = TroupeButtonSize.Touch,
                )
                TroupeButton(
                    text = HostsCopy.CAMERA_NOT_NOW,
                    onClick = { onEvent(ScanQrEvent.Back) },
                    modifier = Modifier.fillMaxWidth(),
                    variant = TroupeButtonVariant.Ghost,
                    size = TroupeButtonSize.Touch,
                )
            }
            TroupeButton(
                text = HostsCopy.SCAN_ENTER_CODE_INSTEAD,
                onClick = { onEvent(ScanQrEvent.EnterCodeInstead) },
                modifier = Modifier.fillMaxWidth(),
                variant = TroupeButtonVariant.Ghost,
                size = TroupeButtonSize.Touch,
            )
        }
    }
}

@Composable
private fun CameraUnavailablePanel(onEvent: (ScanQrEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Box(Modifier.fillMaxSize().padding(horizontal = 24.dp), contentAlignment = Alignment.Center) {
        Column(
            Modifier.fillMaxWidth().widthIn(max = 384.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Icon(TroupeIcons.Camera, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(32.dp))
            Text(
                text = HostsCopy.CAMERA_DENIED_BODY,
                style = TroupeTheme.typography.body,
                color = colors.mutedForeground,
                textAlign = TextAlign.Center,
            )
            TroupeButton(
                text = HostsCopy.SCAN_ENTER_CODE_INSTEAD,
                onClick = { onEvent(ScanQrEvent.EnterCodeInstead) },
                modifier = Modifier.fillMaxWidth(),
                variant = TroupeButtonVariant.Secondary,
                size = TroupeButtonSize.Touch,
            )
        }
    }
}

/** Four 24dp corner brackets; drawn on the canvas so they stay crisp at any density. */
@Composable
private fun FinderBrackets(modifier: Modifier) {
    val ink = TroupeTheme.colors.foreground
    Canvas(modifier) {
        val leg = 24.dp.toPx()
        val stroke = 3.dp.toPx()
        val inset = stroke / 2f
        val w = size.width
        val h = size.height
        fun line(from: Offset, to: Offset) = drawLine(
            color = ink,
            start = from,
            end = to,
            strokeWidth = stroke,
            cap = StrokeCap.Round,
        )
        line(Offset(inset, inset), Offset(inset + leg, inset))
        line(Offset(inset, inset), Offset(inset, inset + leg))
        line(Offset(w - inset, inset), Offset(w - inset - leg, inset))
        line(Offset(w - inset, inset), Offset(w - inset, inset + leg))
        line(Offset(inset, h - inset), Offset(inset + leg, h - inset))
        line(Offset(inset, h - inset), Offset(inset, h - inset - leg))
        line(Offset(w - inset, h - inset), Offset(w - inset - leg, h - inset))
        line(Offset(w - inset, h - inset), Offset(w - inset, h - inset - leg))
        // A faint full frame keeps the finder readable on a bright preview.
        drawRect(
            color = ink.copy(alpha = 0.25f),
            topLeft = Offset(inset, inset),
            size = androidx.compose.ui.geometry.Size(w - stroke, h - stroke),
            style = androidx.compose.ui.graphics.drawscope.Stroke(width = 1.dp.toPx()),
        )
    }
}

/** A quiet stand-in surface for previews without a camera (`preview` slot default in tests). */
@Composable
fun FakeCameraPreview(modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Box(modifier.background(Color.Black.copy(alpha = 0.86f))) {
        Box(
            Modifier
                .align(Alignment.Center)
                .width(180.dp)
                .height(180.dp)
                .background(colors.foreground.copy(alpha = 0.06f)),
        )
    }
}
