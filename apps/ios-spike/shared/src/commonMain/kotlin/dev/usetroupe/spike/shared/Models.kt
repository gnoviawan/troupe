package dev.usetroupe.spike.shared

import dev.usetroupe.android.feature.chat.transcript.markdown.MdBlock

/** One row of the project list, already shaped for a screen (no value classes, no JsonElement). */
data class ProjectRow(
    val id: String,
    val name: String,
    val path: String,
    /** One of the nine desktop project tints: blue, purple, green, yellow, red, cyan, pink, orange, gray. */
    val color: String,
    val chats: Int,
    val isDefault: Boolean,
)

enum class Speaker { User, Agent }

/** One transcript bubble. [blocks] is the Android parser's AST of [text]; user prompts stay plain. */
data class TranscriptMessage(
    val id: String,
    val speaker: Speaker,
    val text: String,
    val blocks: List<MdBlock>,
)

data class Transcript(
    val projectName: String,
    val title: String,
    val messages: List<TranscriptMessage>,
    /** True until the fake host has sent the last chunk of the last reply. */
    val streaming: Boolean,
)
