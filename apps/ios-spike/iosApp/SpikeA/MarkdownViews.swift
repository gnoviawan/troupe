import SwiftUI
import TroupeCore

/// Draws the Android parser's AST natively. SKIE turns each sealed Kotlin interface into a Swift
/// enum through `onEnum(of:)`, so these switches are exhaustive.
struct MarkdownBlocksView: View {
    let blocks: [any MdBlock]

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                MarkdownBlockView(block: block)
            }
        }
    }
}

private struct MarkdownBlockView: View {
    let block: any MdBlock

    var body: some View {
        switch onEnum(of: block) {
        case .mdParagraph(let paragraph):
            Text(inlineText(paragraph.inlines))
        case .mdHeading(let heading):
            Text(inlineText(heading.inlines))
                .font(heading.level <= 2 ? .title3 : .headline)
                .fontWeight(.semibold)
        case .mdList(let list):
            VStack(alignment: .leading, spacing: 6) {
                ForEach(Array(list.items.enumerated()), id: \.offset) { index, item in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text(listMarker(list, index, item))
                        MarkdownBlocksView(blocks: item.blocks)
                    }
                }
            }
        case .mdBlockquote(let quote):
            HStack(spacing: 12) {
                RoundedRectangle(cornerRadius: 1.5).fill(Color(.separator)).frame(width: 3)
                MarkdownBlocksView(blocks: quote.blocks).foregroundStyle(.secondary)
            }
            .fixedSize(horizontal: false, vertical: true)
        case .mdThematicBreak:
            Divider()
        case .mdCodeBlock(let code):
            ScrollView(.horizontal, showsIndicators: false) {
                Text(code.code)
                    .font(.system(.footnote, design: .monospaced))
                    .padding(12)
            }
            .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 10))
        case .mdTable(let table):
            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 6) {
                GridRow {
                    ForEach(table.header.indices, id: \.self) { column in
                        Text(inlineText(table.header[column])).fontWeight(.semibold)
                    }
                }
                Divider()
                ForEach(table.rows.indices, id: \.self) { row in
                    GridRow {
                        ForEach(table.rows[row].indices, id: \.self) { column in
                            Text(inlineText(table.rows[row][column]))
                        }
                    }
                }
            }
            .font(.subheadline)
        case .mdGallery(let gallery):
            Text("\(gallery.images.count) images")
        }
    }
}

private func listMarker(_ list: MdList, _ index: Int, _ item: MdListItem) -> String {
    if let task = item.task {
        return task.boolValue ? "☑" : "☐"
    }
    return list.ordered ? "\(Int(list.start) + index)." : "•"
}

private func inlineText(_ nodes: [any MdInline]) -> AttributedString {
    var out = AttributedString()
    for node in nodes {
        switch onEnum(of: node) {
        case .mdText(let text):
            out += AttributedString(text.text)
        case .mdStrong(let strong):
            out += adding(.stronglyEmphasized, to: inlineText(strong.children))
        case .mdEmphasis(let emphasis):
            out += adding(.emphasized, to: inlineText(emphasis.children))
        case .mdStrike(let strike):
            out += adding(.strikethrough, to: inlineText(strike.children))
        case .mdCode(let code):
            var run = AttributedString(code.code)
            run.inlinePresentationIntent = .code
            run.backgroundColor = Color(.tertiarySystemFill)
            out += run
        case .mdLink(let link):
            var run = inlineText(link.children)
            run.link = URL(string: link.href)
            out += run
        case .mdUrlChip(let chip):
            var run = AttributedString(chip.url)
            run.link = URL(string: chip.url)
            out += run
        case .mdFilePath(let path):
            var run = AttributedString(path.label)
            run.inlinePresentationIntent = .code
            run.foregroundColor = Color.accentColor
            out += run
        case .mdImage(let image):
            out += AttributedString("[\(image.alt)]")
        case .mdHardBreak:
            out += AttributedString("\n")
        }
    }
    return out
}

private func adding(_ intent: InlinePresentationIntent, to text: AttributedString) -> AttributedString {
    var styled = text
    for run in text.runs {
        styled[run.range].inlinePresentationIntent = (run.inlinePresentationIntent ?? []).union(intent)
    }
    return styled
}
