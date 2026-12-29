package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable

/** An agent, a model and an effort that a chat ran on: one tap picks all three again. */
@Immutable
data class RecentPick(
    val agentId: String,
    val modelId: String,
    /** The model's name as the list shows it. */
    val model: String,
    /** Null when the model has none. */
    val effort: OptionChoice? = null,
)

/** What is known of the agent as a whole, whatever its picked model says of itself. */
@Immutable
data class AgentSettings(
    /** None of its models has effort levels: they come with the model, or the agent sees to it. */
    val setsEffortItself: Boolean = false,
    /** Some model has other settings, so the line for them keeps its place on one that has none. */
    val hasOthers: Boolean = false,
)
