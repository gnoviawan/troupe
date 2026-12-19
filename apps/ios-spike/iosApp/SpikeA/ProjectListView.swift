import SwiftUI
import TroupeCore

struct ProjectListView: View {
    let store: SpikeStore
    @State private var rows: [ProjectRow]

    init(store: SpikeStore) {
        self.store = store
        _rows = State(initialValue: store.projects.value)
    }

    var body: some View {
        List(rows, id: \.id) { row in
            NavigationLink(value: row.id) {
                ProjectRowView(row: row)
            }
        }
        .navigationTitle("Projects")
        // swift-api:begin
        .task {
            for await value in store.projects {
                rows = value
            }
        }
        // swift-api:end
        .onAppear {
            guard !rows.isEmpty else { return }
            // Runs after the run-loop turn that committed the first frame with rows.
            DispatchQueue.main.async { LaunchMarker.shared.firstFrame(variant: "A") }
        }
    }
}

private struct ProjectRowView: View {
    let row: ProjectRow
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 6))
            : AnyLayout(HStackLayout(alignment: .center, spacing: 12))
        layout {
            HStack(spacing: 12) {
                Circle().fill(projectTint(row.color)).frame(width: 12, height: 12)
                VStack(alignment: .leading, spacing: 2) {
                    Text(row.name).font(.body)
                    Text(row.path).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            if !typeSize.isAccessibilitySize { Spacer(minLength: 0) }
            Text(row.isDefault ? "default · \(row.chats)" : "\(row.chats)")
                .font(.subheadline)
                .foregroundStyle(.secondary)
        }
    }
}

func projectTint(_ token: String) -> Color {
    switch token {
    case "blue": return Color(red: 0.23, green: 0.51, blue: 0.96)
    case "purple": return Color(red: 0.55, green: 0.36, blue: 0.96)
    case "green": return Color(red: 0.13, green: 0.77, blue: 0.37)
    case "yellow": return Color(red: 0.92, green: 0.70, blue: 0.03)
    case "red": return Color(red: 0.94, green: 0.27, blue: 0.27)
    case "cyan": return Color(red: 0.02, green: 0.71, blue: 0.83)
    case "pink": return Color(red: 0.93, green: 0.28, blue: 0.60)
    case "orange": return Color(red: 0.98, green: 0.45, blue: 0.09)
    default: return Color(red: 0.61, green: 0.64, blue: 0.69)
    }
}
