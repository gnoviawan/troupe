package dev.usetroupe.android.feature.hosts

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import android.util.Log
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.common.InputImage
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicLong

/**
 * The barcode seam. The real implementation is [MlKitQrScanner]; screenshots and tests pass a fake
 * so nothing touches a camera.
 */
fun interface QrScanner {
    /** Decode one camera frame; [onCode] receives the first QR payload in it. */
    fun scan(image: ImageProxy, onCode: (String) -> Unit)
}

/** ML Kit barcode scanning (`com.google.mlkit:barcode-scanning`, bundled model, offline). */
@androidx.annotation.OptIn(androidx.camera.core.ExperimentalGetImage::class)
class MlKitQrScanner : QrScanner {
    private val client = BarcodeScanning.getClient()

    override fun scan(image: ImageProxy, onCode: (String) -> Unit) {
        val media = image.image
        if (media == null) {
            image.close()
            return
        }
        val input = InputImage.fromMediaImage(media, image.imageInfo.rotationDegrees)
        client.process(input)
            .addOnSuccessListener { barcodes ->
                barcodes.firstOrNull { it.format == Barcode.FORMAT_QR_CODE && !it.rawValue.isNullOrBlank() }
                    ?.rawValue
                    ?.let(onCode)
            }
            .addOnFailureListener { error ->
                Log.w(TAG, "barcode scan failed: ${error.message}")
            }
            .addOnCompleteListener {
                // The frame is only valid until the analyzer returns control of it.
                image.close()
            }
    }

    private companion object {
        const val TAG = "TroupeQrScanner"
    }
}

/**
 * A live camera preview with QR analysis, bound to the current lifecycle. `torchOn` follows the
 * screen's flashlight control. A host that pairs with a code never leaves this screen without one,
 * so a decoded value is throttled to one delivery per second: a held camera would otherwise decode
 * the same code on every frame.
 */
@SuppressLint("MissingPermission")
@Composable
fun CameraXScannerPreview(
    modifier: Modifier = Modifier,
    torchOn: Boolean = false,
    onCode: (String) -> Unit,
    scanner: QrScanner = remember { MlKitQrScanner() },
) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val currentOnCode by rememberUpdatedState(onCode)
    val currentScanner by rememberUpdatedState(scanner)
    val previewView = remember {
        PreviewView(context).apply {
            scaleType = PreviewView.ScaleType.FILL_CENTER
            implementationMode = PreviewView.ImplementationMode.COMPATIBLE
        }
    }
    val executor = remember { Executors.newSingleThreadExecutor() }
    val lastDelivery = remember { AtomicLong(0L) }
    var camera by remember { mutableStateOf<Camera?>(null) }

    AndroidView(factory = { previewView }, modifier = modifier)

    DisposableEffect(previewView, lifecycleOwner) {
        var provider: ProcessCameraProvider? = null
        val permitted = ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
            PackageManager.PERMISSION_GRANTED
        if (!permitted) {
            Log.i(TAG, "camera permission is not granted; scanner not bound")
            onDispose { executor.shutdown() }
        } else {
            val future = ProcessCameraProvider.getInstance(context)
            future.addListener(
                {
                    try {
                        val cameraProvider = future.get()
                        provider = cameraProvider
                        val preview = Preview.Builder().build().also {
                            it.surfaceProvider = previewView.surfaceProvider
                        }
                        val analysis = ImageAnalysis.Builder()
                            .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                            .build()
                        analysis.setAnalyzer(executor) { image ->
                            currentScanner.scan(image) { code ->
                                val now = System.currentTimeMillis()
                                val previous = lastDelivery.get()
                                if (now - previous >= 1000 && lastDelivery.compareAndSet(previous, now)) {
                                    currentOnCode(code)
                                }
                            }
                        }
                        cameraProvider.unbindAll()
                        camera = cameraProvider.bindToLifecycle(
                            lifecycleOwner,
                            CameraSelector.DEFAULT_BACK_CAMERA,
                            preview,
                            analysis,
                        )
                        Log.i(TAG, "camera bound for QR scanning")
                    } catch (error: Exception) {
                        Log.w(TAG, "could not bind the camera: ${error.message}")
                    }
                },
                ContextCompat.getMainExecutor(context),
            )
            onDispose {
                Log.i(TAG, "unbinding camera")
                provider?.unbindAll()
                camera = null
                executor.shutdown()
            }
        }
    }

    LaunchedEffect(torchOn, camera) {
        camera?.cameraControl?.enableTorch(torchOn)
    }
}

/** Requests `android.permission.CAMERA`; the result feeds [ScanQrEvent.PermissionGranted] or [ScanQrEvent.PermissionDenied]. */
@Composable
fun rememberCameraPermissionPrompt(onResult: (Boolean) -> Unit): () -> Unit {
    val current by rememberUpdatedState(onResult)
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        current(granted)
    }
    return remember(launcher) { { launcher.launch(Manifest.permission.CAMERA) } }
}

fun openAppSettings(context: Context) {
    val intent = Intent(
        Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
        Uri.fromParts("package", context.packageName, null),
    ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    context.startActivity(intent)
}

private const val TAG = "TroupeHostsScan"
