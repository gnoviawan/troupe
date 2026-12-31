package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.runtime.Immutable

/**
 * The parsed shape of an assistant reply. Every node is plain immutable data with structural
 * equality, so Compose skips a block whose parse did not change while a reply streams.
 *
 * The set mirrors what the PWA renders through Streamdown plus its rewrites
 * (`components/chat/chat-agent-prose.tsx`): GFM blocks, bare-URL chips
 * (`chat-markdown-bare-links.ts`), file-path links (`chat-markdown-file-links.ts`) and image
 * galleries (`chat-markdown-images.ts`).
 */
@Immutable
sealed interface MdBlock

@Immutable
data class MdParagraph(val inlines: List<MdInline>) : MdBlock

/** ATX heading `#`..`######`. [id] is the GitHub-style slug used by `#fragment` links. */
@Immutable
data class MdHeading(val level: Int, val inlines: List<MdInline>, val id: String) : MdBlock

@Immutable
data class MdList(val ordered: Boolean, val start: Int, val items: List<MdListItem>) : MdBlock

/** [task] is null for a plain item, else the GFM `- [ ]` / `- [x]` state. */
@Immutable
data class MdListItem(val task: Boolean?, val blocks: List<MdBlock>)

@Immutable
data class MdBlockquote(val blocks: List<MdBlock>) : MdBlock

@Immutable
data object MdThematicBreak : MdBlock

/**
 * A fenced code block. [language] is the fence info's language lowercased, or null; [title] is
 * the file name the info names, if any ([FenceInfo]). [closed] is false while the closing fence
 * has not arrived yet (a streaming reply).
 */
@Immutable
data class MdCodeBlock(val language: String?, val code: String, val closed: Boolean, val title: String? = null) : MdBlock

enum class MdAlign { Start, Center, End }

/**
 * A GFM table. [headerText] and [rowText] keep each cell's source text (trimmed, unescaped `\|`)
 * for the copy and download formats.
 */
@Immutable
data class MdTable(
    val alignments: List<MdAlign>,
    val header: List<List<MdInline>>,
    val rows: List<List<List<MdInline>>>,
    val headerText: List<String>,
    val rowText: List<List<String>>,
) : MdBlock

/** A run of two or more image-only paragraphs (`<termul-gallery>`). */
@Immutable
data class MdGallery(val images: List<MdImage>) : MdBlock

@Immutable
sealed interface MdInline

@Immutable
data class MdText(val text: String) : MdInline

@Immutable
data class MdStrong(val children: List<MdInline>) : MdInline

@Immutable
data class MdEmphasis(val children: List<MdInline>) : MdInline

@Immutable
data class MdStrike(val children: List<MdInline>) : MdInline

@Immutable
data class MdCode(val code: String) : MdInline

/** A formula in TeX, in the line or, with [display], at the size it has on a line of its own. */
@Immutable
data class MdMath(val tex: String, val display: Boolean) : MdInline

/**
 * `[label](href)`. [incomplete] marks a link whose `(...)` has not finished streaming
 * (Streamdown's `streamdown:incomplete-link`); it renders as a link but does nothing on tap.
 */
@Immutable
data class MdLink(val href: String, val children: List<MdInline>, val incomplete: Boolean = false) : MdInline

/** A bare `https://` URL or `<https://...>` autolink: the link chip. */
@Immutable
data class MdUrlChip(val url: String) : MdInline

/**
 * A local path in prose, or with [linked] a link to one (`#L42` becomes [line] 42): opens the
 * editor. A linked picture also shows under the text.
 */
@Immutable
data class MdFilePath(val path: String, val line: Int?, val label: String, val linked: Boolean = false) : MdInline

/** `![alt](url)`. */
@Immutable
data class MdImage(val alt: String, val url: String) : MdInline

/** A hard line break (two trailing spaces or a backslash before the newline). */
@Immutable
data object MdHardBreak : MdInline
