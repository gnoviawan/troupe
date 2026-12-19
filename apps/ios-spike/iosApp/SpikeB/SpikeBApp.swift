import SwiftUI
import TroupeCompose
import UIKit

/// Variant B: Compose Multiplatform draws everything; Swift only hosts the view controller.
@main
struct SpikeBApp: App {
    init() {
        ProcessStart.record()
    }

    var body: some Scene {
        WindowGroup {
            ComposeHost().ignoresSafeArea()
        }
    }
}

private struct ComposeHost: UIViewControllerRepresentable {
    func makeUIViewController(context: Context) -> UIViewController {
        MainViewControllerKt.MainViewController(initialProject: UserDefaults.standard.string(forKey: "openProject"))
    }

    func updateUIViewController(_ controller: UIViewController, context: Context) {}
}
