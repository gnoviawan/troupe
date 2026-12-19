import SwiftUI
import TroupeCore

/// Variant A: SwiftUI over the shared Kotlin store, bridged by SKIE.
@main
struct SpikeAApp: App {
    private let store = SpikeStore()
    /// `simctl launch ... -openProject <id>` opens that project's chat (a launch argument lands in UserDefaults).
    @State private var path: [String] = UserDefaults.standard.string(forKey: "openProject").map { [$0] } ?? []

    init() {
        ProcessStart.record()
    }

    var body: some Scene {
        WindowGroup {
            NavigationStack(path: $path) {
                ProjectListView(store: store)
                    .navigationDestination(for: String.self) { projectId in
                        TranscriptView(store: store, projectId: projectId)
                    }
            }
        }
    }
}
