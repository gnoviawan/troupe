package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow

/**
 * The in-app scanner (a-scan): the camera fills the screen, a corner-only frame with everything
 * outside it dimmed, Close and the torch in the top bar, and a small sheet that says where the code
 * is, asks for the camera when needed, and offers "Enter a code instead".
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
    val granted = state.permission == CameraPermission.Granted
    val live = granted && state.cameraAvailable
    BoxWithConstraints(modifier.fillMaxSize().background(CameraGround)) {
        val frame = min(236.dp, maxWidth - 96.dp)
        val frameTop = maxHeight * 0.4f - frame / 2
        if (live) {
            preview(Modifier.fillMaxSize(), state.torchOn) { raw -> onEvent(ScanQrEvent.CodeScanned(raw)) }
            FinderOverlay(frameTop = frameTop, frameSize = frame, modifier = Modifier.fillMaxSize())
            Text(
                text = ConnectCopy.SCAN_HINT,
                style = TroupeTheme.typography.body.copy(lineHeight = connectBodyStyle().lineHeight),
                color = Color.White,
                textAlign = TextAlign.Center,
                modifier = Modifier
                    .fillMaxWidth()
                    .offset(y = frameTop + frame + 20.dp)
                    .padding(horizontal = 24.dp),
            )
        }

        Row(
            Modifier
                .fillMaxWidth()
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                .heightIn(min = 56.dp)
                .padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TroupeIconButton(
                icon = TroupeIcons.X,
                contentDescription = ConnectCopy.CLOSE,
                onClick = { onEvent(ScanQrEvent.Back) },
                size = 48.dp,
                iconSize = 22.dp,
                tint = Color.White,
            )
            Text(
                text = ConnectCopy.SCAN_QR,
                style = TroupeTheme.typography.sheetTitle,
                color = Color.White,
                maxLines = 1,
                modifier = Modifier.weight(1f).padding(start = 8.dp).semantics { heading() },
            )
            if (live && state.torchAvailable) {
                TroupeIconButton(
                    icon = TroupeIcons.Zap,
                    contentDescription = if (state.torchOn) ConnectCopy.TORCH_OFF else ConnectCopy.TORCH_ON,
                    onClick = { onEvent(ScanQrEvent.ToggleTorch) },
                    modifier = if (state.torchOn) Modifier.background(Color.White.copy(alpha = 0.2f), TroupeRadii.Full) else Modifier,
                    size = 48.dp,
                    iconSize = 22.dp,
                    tint = Color.White,
                )
            }
        }

        ScanSheet(state, onEvent, Modifier.align(Alignment.BottomCenter))
    }
}

/** The bottom sheet: where the code is, or the camera ask, or the scan's progress, and one way out. */
@Composable
private fun ScanSheet(state: ScanQrUiState, onEvent: (ScanQrEvent) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(topStart = 22.dp, topEnd = 22.dp)
    Column(
        modifier
            .fillMaxWidth()
            .troupeShadow(TroupeTheme.shadows.xl, shape, fill = colors.popover)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))
            .padding(start = 20.dp, end = 20.dp, top = 20.dp, bottom = 16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        when {
            state.permission == CameraPermission.Denied || state.permission == CameraPermission.PermanentlyDenied -> {
                SheetLine(TroupeIcons.Camera, ConnectCopy.CAMERA_OFF)
                GateButton(text = ConnectCopy.OPEN_SETTINGS, onClick = { onEvent(ScanQrEvent.OpenSettings) })
            }
            state.permission == CameraPermission.Unknown -> {
                SheetLine(TroupeIcons.Camera, ConnectCopy.CAMERA_RATIONALE)
                GateButton(text = ConnectCopy.ALLOW_CAMERA, onClick = { onEvent(ScanQrEvent.RequestPermission) })
            }
            !state.cameraAvailable -> SheetLine(TroupeIcons.Camera, ConnectCopy.CAMERA_UNAVAILABLE)
            state.connecting -> Row(
                Modifier.fillMaxWidth().heightIn(min = 48.dp).semantics { liveRegion = LiveRegionMode.Polite },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                TroupeSpinner(size = 16.dp)
                Text(ConnectCopy.CONNECTING, style = TroupeTheme.typography.body, color = colors.mutedForeground)
            }
            else -> Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Icon(
                    TroupeIcons.Monitor,
                    contentDescription = null,
                    tint = colors.mutedForeground,
                    modifier = Modifier.padding(top = 2.dp).size(20.dp),
                )
                Column(Modifier.weight(1f)) {
                    Text(
                        text = ConnectCopy.WHERE_TITLE,
                        style = TroupeTheme.typography.body.copy(fontWeight = FontWeight.Medium),
                        color = colors.foreground,
                    )
                    Text(ConnectCopy.WHERE_BODY, style = connectBodyStyle(), color = colors.mutedForeground)
                }
            }
        }
        if (state.error != null && state.permission == CameraPermission.Granted) {
            Text(
                text = state.error,
                style = TroupeTheme.typography.body,
                color = colors.destructive,
                modifier = Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
        GateButton(
            text = ConnectCopy.ENTER_CODE_INSTEAD,
            onClick = { onEvent(ScanQrEvent.EnterCodeInstead) },
            variant = TroupeButtonVariant.Secondary,
            leadingIcon = TroupeIcons.Hash,
        )
    }
}

@Composable
private fun SheetLine(icon: ImageVector, text: String) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(icon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(20.dp))
        Text(text, style = TroupeTheme.typography.body.copy(fontWeight = FontWeight.Medium), color = colors.foreground)
    }
}

/** Dims everything outside the frame (no fill inside it) and draws its four rounded corners. */
@Composable
private fun FinderOverlay(frameTop: Dp, frameSize: Dp, modifier: Modifier) {
    Canvas(modifier) {
        val side = frameSize.toPx()
        val left = (size.width - side) / 2f
        val top = frameTop.toPx()
        val radius = 24.dp.toPx()
        val frame = Rect(left, top, left + side, top + side)
        val dim = Path().apply {
            fillType = PathFillType.EvenOdd
            addRect(Rect(0f, 0f, size.width, size.height))
            addRoundRect(RoundRect(frame, CornerRadius(radius)))
        }
        drawPath(dim, Color.Black.copy(alpha = 0.55f))

        val leg = 40.dp.toPx()
        val r = radius
        val corners = Path().apply {
            moveTo(frame.left, frame.top + leg)
            lineTo(frame.left, frame.top + r)
            arcTo(Rect(frame.left, frame.top, frame.left + 2 * r, frame.top + 2 * r), 180f, 90f, false)
            lineTo(frame.left + leg, frame.top)

            moveTo(frame.right - leg, frame.top)
            lineTo(frame.right - r, frame.top)
            arcTo(Rect(frame.right - 2 * r, frame.top, frame.right, frame.top + 2 * r), 270f, 90f, false)
            lineTo(frame.right, frame.top + leg)

            moveTo(frame.right, frame.bottom - leg)
            lineTo(frame.right, frame.bottom - r)
            arcTo(Rect(frame.right - 2 * r, frame.bottom - 2 * r, frame.right, frame.bottom), 0f, 90f, false)
            lineTo(frame.right - leg, frame.bottom)

            moveTo(frame.left + leg, frame.bottom)
            lineTo(frame.left + r, frame.bottom)
            arcTo(Rect(frame.left, frame.bottom - 2 * r, frame.left + 2 * r, frame.bottom), 90f, 90f, false)
            lineTo(frame.left, frame.bottom - leg)
        }
        drawPath(corners, Color.White, style = Stroke(width = 4.dp.toPx(), cap = StrokeCap.Round))
    }
}

/** The camera's ground under the preview: near black in both themes, like a viewfinder. */
private val CameraGround = Color(0xFF060708)

/** A quiet stand-in surface for previews without a camera (`preview` slot default in tests). */
@Composable
fun FakeCameraPreview(modifier: Modifier = Modifier) {
    Box(modifier.background(Color(0xFF15171A)))
}
