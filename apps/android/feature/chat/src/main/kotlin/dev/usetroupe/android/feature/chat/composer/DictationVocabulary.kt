package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.composer.PromptToken

/** Recognizers take a short list; the names nearest to this chat come first. */
private const val VOCABULARY_MAX = 100

/** The names a dictated prompt in this chat is likely to say. */
internal fun ComposerUiState.dictationVocabulary(): List<String> = vocabulary(draft, assist, picker, projects = emptyList())

internal fun LauncherUiState.dictationVocabulary(): List<String> =
    vocabulary(draft, assist, picker, projects = listOfNotNull(projectName) + projects.map { it.name })

private fun vocabulary(draft: ComposerDraft, assist: ComposerAssist, picker: ModelPickerState, projects: List<String>): List<String> {
    val files = draft.tokens.mapNotNull { (it.token as? PromptToken.File)?.display } +
        (assist.files as? FileSearch.Done)?.files.orEmpty().map { it.path }
    return (
        listOfNotNull(assist.projectName) + projects.take(20) +
            files.map { it.trimEnd('/').substringAfterLast('/') } +
            assist.commands.map { it.name } + assist.skills.map { it.name } +
            picker.agentName + picker.agents.filter { it.group == AgentGroup.Ready }.map { it.name }
        )
        .map(String::trim).filter { it.isNotEmpty() }.distinct().take(VOCABULARY_MAX)
}
