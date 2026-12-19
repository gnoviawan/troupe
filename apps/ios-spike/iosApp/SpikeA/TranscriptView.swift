import SwiftUI
import TroupeCore

struct TranscriptView: View {
    let store: SpikeStore
    let projectId: String
    @State private var transcript: Transcript?

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 16) {
                ForEach(transcript?.messages ?? [], id: \.id) { message in
                    MessageView(message: message)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
        }
        .navigationTitle(transcript?.title ?? "")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: projectId) {
            for await value in store.transcript(projectId: projectId) {
                transcript = value
            }
        }
    }
}

private struct MessageView: View {
    let message: TranscriptMessage

    var body: some View {
        switch message.speaker {
        case .user:
            HStack {
                Spacer(minLength: 48)
                Text(message.text)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 18))
            }
        case .agent:
            MarkdownBlocksView(blocks: message.blocks)
        }
    }
}
