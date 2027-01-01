package dev.usetroupe.android.feature.hosts

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier

/** False when the phone is known to have no camera; the scan page then says so and asks for nothing. */
expect val hasCamera: Boolean

/**
 * A live camera preview with QR analysis, bound to the current lifecycle. `torchOn` follows the
 * screen's flashlight control. A host that pairs with a code never leaves this screen without one,
 * so a decoded value is throttled to one delivery per second: a held camera would otherwise decode
 * the same code on every frame.
 */
@Composable
internal expect fun QrScannerPreview(modifier: Modifier = Modifier, torchOn: Boolean = false, onCode: (String) -> Unit)

/** Asks for the camera; the result feeds [ScanQrEvent.PermissionGranted] or [ScanQrEvent.PermissionDenied]. */
@Composable
expect fun rememberCameraPermissionPrompt(onResult: (Boolean) -> Unit): () -> Unit
