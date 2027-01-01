package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.uikit.LocalUIViewController
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.ioDispatcher
import kotlin.coroutines.resume
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import platform.AVFoundation.AVAuthorizationStatusAuthorized
import platform.AVFoundation.AVAuthorizationStatusNotDetermined
import platform.AVFoundation.AVCaptureDevice
import platform.AVFoundation.AVMediaTypeVideo
import platform.AVFoundation.authorizationStatusForMediaType
import platform.AVFoundation.requestAccessForMediaType
import platform.Foundation.NSFileManager
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSURL
import platform.Foundation.NSUUID
import platform.Foundation.writeToURL
import platform.PhotosUI.PHPickerConfiguration
import platform.PhotosUI.PHPickerConfigurationAssetRepresentationModeCurrent
import platform.PhotosUI.PHPickerFilter
import platform.PhotosUI.PHPickerResult
import platform.PhotosUI.PHPickerViewController
import platform.PhotosUI.PHPickerViewControllerDelegateProtocol
import platform.UIKit.UIDocumentPickerDelegateProtocol
import platform.UIKit.UIDocumentPickerViewController
import platform.UIKit.UIImage
import platform.UIKit.UIImageJPEGRepresentation
import platform.UIKit.UIImagePickerController
import platform.UIKit.UIImagePickerControllerDelegateProtocol
import platform.UIKit.UIImagePickerControllerOriginalImage
import platform.UIKit.UIImagePickerControllerSourceType
import platform.UIKit.UIModalPresentationFullScreen
import platform.UIKit.UINavigationControllerDelegateProtocol
import platform.UIKit.UIUserInterfaceStyle
import platform.UIKit.UIViewController
import platform.UniformTypeIdentifiers.UTTypeData
import platform.UniformTypeIdentifiers.UTTypeImage
import platform.darwin.NSObject

/**
 * The system's own pages behind the rows: the photo picker and the document picker, which run outside of the app
 * and need no permission, and the camera, which asks at its first tap. The read runs off the main thread and
 * comes back through [Picks], since a photo or a file can still be in a cloud.
 */
@Composable
internal actual fun rememberAttachmentPickers(onAssist: (AssistEvent) -> Unit): (AttachSource) -> Unit {
    val page = LocalUIViewController.current
    val scope = rememberCoroutineScope()
    val assist by rememberUpdatedState(onAssist)
    val dark by rememberUpdatedState(TroupeTheme.colors.isDark)
    val pickers = remember(page) { Pickers(page, scope, isDark = { dark }) { assist(it) } }
    DisposableEffect(pickers) { onDispose { pickers.close() } }
    return pickers::open
}

/** The system's pages do not hold whom they answer, so the composer does, and takes them with it when it goes. */
private class Pickers(
    private val page: UIViewController,
    private val scope: CoroutineScope,
    private val isDark: () -> Boolean,
    private val onAssist: (AssistEvent) -> Unit,
) : NSObject(),
    PHPickerViewControllerDelegateProtocol,
    UIDocumentPickerDelegateProtocol,
    UIImagePickerControllerDelegateProtocol,
    UINavigationControllerDelegateProtocol {
    private val picks = Picks(scope, onAssist)
    private var shown: UIViewController? = null

    fun open(source: AttachSource) = when (source) {
        AttachSource.Photo -> openPhotos()
        AttachSource.File -> openFiles()
        AttachSource.Camera -> askForCamera()
    }

    private fun openPhotos() {
        val configuration = PHPickerConfiguration().apply {
            filter = PHPickerFilter.imagesFilter
            // The file as it is: the reader makes the JPEG, and once is enough.
            preferredAssetRepresentationMode = PHPickerConfigurationAssetRepresentationModeCurrent
        }
        show(PHPickerViewController(configuration).also { it.delegate = this })
    }

    /** Any one file, but no folder. */
    private fun openFiles() = show(UIDocumentPickerViewController(forOpeningContentTypes = listOf(UTTypeData), asCopy = false).also { it.delegate = this })

    private fun askForCamera() {
        if (!UIImagePickerController.isSourceTypeAvailable(UIImagePickerControllerSourceType.UIImagePickerControllerSourceTypeCamera)) {
            return onAssist(AssistEvent.Refused("No camera on this phone."))
        }
        when (AVCaptureDevice.authorizationStatusForMediaType(AVMediaTypeVideo)) {
            AVAuthorizationStatusAuthorized -> openCamera()
            AVAuthorizationStatusNotDetermined -> AVCaptureDevice.requestAccessForMediaType(AVMediaTypeVideo) { granted ->
                scope.launch { if (granted) openCamera() else onAssist(AssistEvent.Refused(NO_CAMERA)) }
            }
            // It asks only once.
            else -> onAssist(AssistEvent.Refused("$NO_CAMERA Turn it on in the settings of this phone."))
        }
    }

    private fun openCamera() {
        val camera = UIImagePickerController()
        camera.sourceType = UIImagePickerControllerSourceType.UIImagePickerControllerSourceTypeCamera
        camera.modalPresentationStyle = UIModalPresentationFullScreen
        camera.delegate = this
        show(camera)
    }

    /** A page of the system has the phone's theme unless it is told the app's. */
    private fun show(picker: UIViewController) {
        picker.overrideUserInterfaceStyle = if (isDark()) UIUserInterfaceStyle.UIUserInterfaceStyleDark else UIUserInterfaceStyle.UIUserInterfaceStyleLight
        page.presentViewController(picker, animated = true, completion = null)
        shown = picker
    }

    fun close() {
        shown?.takeIf { it.presentingViewController != null }?.dismissViewControllerAnimated(false, completion = null)
        shown = null
    }

    override fun picker(picker: PHPickerViewController, didFinishPicking: List<*>) {
        picker.dismissViewControllerAnimated(true, completion = null)
        val photo = (didFinishPicking.firstOrNull() as? PHPickerResult)?.itemProvider ?: return
        picks.add {
            suspendCancellableCoroutine { answer ->
                val fetch = photo.loadFileRepresentationForTypeIdentifier(UTTypeImage.identifier) { file, _ ->
                    // The file is gone when this returns.
                    answer.resume(AttachmentReader.read { PickedUrl(checkNotNull(file)) })
                }
                answer.invokeOnCancellation { fetch.cancel() }
            }
        }
    }

    override fun documentPicker(controller: UIDocumentPickerViewController, didPickDocumentsAtURLs: List<*>) {
        val file = didPickDocumentsAtURLs.firstOrNull() as? NSURL ?: return
        read {
            val lent = file.startAccessingSecurityScopedResource()
            try {
                AttachmentReader.read { PickedUrl(file) }
            } finally {
                if (lent) file.stopAccessingSecurityScopedResource()
            }
        }
    }

    override fun imagePickerController(picker: UIImagePickerController, didFinishPickingMediaWithInfo: Map<Any?, *>) {
        picker.dismissViewControllerAnimated(true, completion = null)
        val photo = didFinishPickingMediaWithInfo[UIImagePickerControllerOriginalImage] as? UIImage
        read {
            val file = NSURL.fileURLWithPath("${NSTemporaryDirectory()}photo-${NSUUID().UUIDString}.jpg")
            try {
                val saved = photo?.let { UIImageJPEGRepresentation(it, 0.95) }?.writeToURL(file, atomically = false)
                if (saved == true) AttachmentReader.read { PickedUrl(file, name = "photo.jpg") } else AssistEvent.Refused("The camera could not save a photo.")
            } finally {
                NSFileManager.defaultManager.removeItemAtURL(file, error = null)
            }
        }
    }

    private fun read(read: () -> AssistEvent) = picks.add { withContext(ioDispatcher) { read() } }
}

private const val NO_CAMERA = "Troupe needs the camera permission to take a photo."
