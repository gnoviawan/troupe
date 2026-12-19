package dev.usetroupe.spike.compose

import androidx.compose.ui.window.ComposeUIViewController
import platform.UIKit.UIViewController

/** The whole variant B app as one view controller; Swift only hosts it. */
@Suppress("FunctionName")
fun MainViewController(initialProject: String?): UIViewController = ComposeUIViewController {
    SpikeApp(initialProject)
}
