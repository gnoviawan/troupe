package dev.usetroupe.android.feature.hosts

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.UIKitInteropProperties
import androidx.compose.ui.viewinterop.UIKitView
import kotlin.time.Duration.Companion.seconds
import kotlin.time.TimeMark
import kotlin.time.TimeSource
import kotlinx.cinterop.readValue
import platform.AVFoundation.AVCaptureConnection
import platform.AVFoundation.AVCaptureDevice
import platform.AVFoundation.AVCaptureDeviceInput
import platform.AVFoundation.AVCaptureMetadataOutput
import platform.AVFoundation.AVCaptureMetadataOutputObjectsDelegateProtocol
import platform.AVFoundation.AVCaptureOutput
import platform.AVFoundation.AVCaptureSession
import platform.AVFoundation.AVCaptureTorchModeOff
import platform.AVFoundation.AVCaptureTorchModeOn
import platform.AVFoundation.AVCaptureVideoPreviewLayer
import platform.AVFoundation.AVLayerVideoGravityResizeAspectFill
import platform.AVFoundation.AVMediaTypeVideo
import platform.AVFoundation.AVMetadataMachineReadableCodeObject
import platform.AVFoundation.AVMetadataObjectTypeQRCode
import platform.AVFoundation.hasTorch
import platform.AVFoundation.requestAccessForMediaType
import platform.AVFoundation.torchMode
import platform.CoreGraphics.CGRectZero
import platform.QuartzCore.CATransaction
import platform.UIKit.UIView
import platform.darwin.NSObject
import platform.darwin.dispatch_async
import platform.darwin.dispatch_get_main_queue
import platform.darwin.dispatch_queue_create

/** The one in the back, which the scan page looks through. A simulator has none. */
private val camera: AVCaptureDevice? get() = AVCaptureDevice.defaultDeviceWithMediaType(AVMediaTypeVideo)

actual val hasCamera: Boolean get() = camera != null

@Composable
internal actual fun QrScannerPreview(modifier: Modifier, torchOn: Boolean, onCode: (String) -> Unit) {
    val code by rememberUpdatedState(onCode)
    val scanner = remember { QrCamera { code(it) } }
    DisposableEffect(scanner) {
        scanner.start()
        onDispose { scanner.stop() }
    }
    LaunchedEffect(scanner, torchOn) { scanner.light(torchOn) }
    // The page's own buttons and words lie over it.
    UIKitView(factory = { scanner.view }, modifier = modifier, properties = UIKitInteropProperties(isInteractive = false, isNativeAccessibilityEnabled = false))
}

/** The camera with the phone's own reader of codes. Whoever starts it stops it. */
private class QrCamera(private val onCode: (String) -> Unit) : NSObject(), AVCaptureMetadataOutputObjectsDelegateProtocol {
    private val session = AVCaptureSession()
    val view: UIView = CameraView(session)

    /** Starting and stopping block for as long as the camera takes. */
    private val queue = dispatch_queue_create("dev.usetroupe.ios.scan", null)
    private var last: TimeMark? = null

    fun start() = dispatch_async(queue) {
        if (session.inputs.isEmpty()) connect()
        session.startRunning()
    }

    fun stop() = dispatch_async(queue) { session.stopRunning() }

    fun light(on: Boolean) = dispatch_async(queue) {
        camera?.takeIf { it.hasTorch && it.lockForConfiguration(null) }?.run {
            torchMode = if (on) AVCaptureTorchModeOn else AVCaptureTorchModeOff
            unlockForConfiguration()
        }
    }

    private fun connect() {
        val input = camera?.let { AVCaptureDeviceInput.deviceInputWithDevice(it, error = null) } ?: return
        val reader = AVCaptureMetadataOutput()
        if (!session.canAddInput(input) || !session.canAddOutput(reader)) return
        session.beginConfiguration()
        session.addInput(input)
        session.addOutput(reader)
        // What it can read is known only now that it has a camera.
        reader.metadataObjectTypes = listOf(AVMetadataObjectTypeQRCode)
        reader.setMetadataObjectsDelegate(this, dispatch_get_main_queue())
        session.commitConfiguration()
    }

    /** On the main thread, for every picture that has a code in it. */
    override fun captureOutput(output: AVCaptureOutput, didOutputMetadataObjects: List<*>, fromConnection: AVCaptureConnection) {
        val text = didOutputMetadataObjects.firstNotNullOfOrNull { (it as? AVMetadataMachineReadableCodeObject)?.stringValue?.ifBlank { null } } ?: return
        if (last?.let { it.elapsedNow() < 1.seconds } == true) return
        last = TimeSource.Monotonic.markNow()
        onCode(text)
    }
}

private class CameraView(session: AVCaptureSession) : UIView(frame = CGRectZero.readValue()) {
    private val picture = AVCaptureVideoPreviewLayer(session = session).also {
        it.videoGravity = AVLayerVideoGravityResizeAspectFill
        layer.addSublayer(it)
    }

    override fun layoutSubviews() {
        super.layoutSubviews()
        // A layer moves to its new size by itself, a quarter of a second behind the page.
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        picture.setFrame(bounds)
        CATransaction.commit()
    }
}

@Composable
actual fun rememberCameraPermissionPrompt(onResult: (Boolean) -> Unit): () -> Unit {
    val answer by rememberUpdatedState(onResult)
    return remember {
        {
            AVCaptureDevice.requestAccessForMediaType(AVMediaTypeVideo) { granted ->
                dispatch_async(dispatch_get_main_queue()) { answer(granted) }
            }
        }
    }
}
