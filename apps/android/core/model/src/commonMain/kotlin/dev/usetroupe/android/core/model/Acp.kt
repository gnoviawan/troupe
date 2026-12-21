package dev.usetroupe.android.core.model

import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject

// ACP types embedded verbatim in Troupe payloads (agent-client-protocol-schema 1.4.0,
// `src/v1/`). ACP skips `None` on the wire, so every optional field is nullable with a
// `null` default. Every `_meta` is kept raw; Troupe puts `_meta["termul/subagent"]` on
// subagent dispatch tool calls.

/** ACP `ContentBlock`, tagged by `type` (`content.rs`). An unknown `type` decodes to [Unknown]. */
@Serializable(with = ContentBlockSerializer::class)
sealed interface ContentBlock {
    @Serializable
    data class Text(
        val text: String,
        val annotations: JsonElement? = null,
        @SerialName("_meta") val meta: JsonElement? = null,
    ) : ContentBlock

    @Serializable
    data class Image(
        val data: String,
        val mimeType: String,
        val uri: String? = null,
        val annotations: JsonElement? = null,
        @SerialName("_meta") val meta: JsonElement? = null,
    ) : ContentBlock

    @Serializable
    data class Audio(
        val data: String,
        val mimeType: String,
        val annotations: JsonElement? = null,
        @SerialName("_meta") val meta: JsonElement? = null,
    ) : ContentBlock

    @Serializable
    data class ResourceLink(
        val uri: String,
        val name: String,
        val title: String? = null,
        val description: String? = null,
        val mimeType: String? = null,
        val size: Long? = null,
        val annotations: JsonElement? = null,
        @SerialName("_meta") val meta: JsonElement? = null,
    ) : ContentBlock

    /** An embedded resource; `resource` is ACP's untagged text-or-blob contents, kept raw. */
    @Serializable
    data class Resource(
        val resource: JsonElement,
        val annotations: JsonElement? = null,
        @SerialName("_meta") val meta: JsonElement? = null,
    ) : ContentBlock

    /** A block `type` this model does not know, kept verbatim. */
    data class Unknown(val raw: JsonObject) : ContentBlock {
        val type: String? get() = raw.string("type")
    }
}

/**
 * ACP `AvailableCommand` (`src/v1/client.rs`): one slash command the agent offers, from
 * `commands_update` and the restored `MaterializedSessionPayload.commands`. ACP requires
 * [description]; the default covers an agent that leaves it out. [input] is ACP's untagged
 * `AvailableCommandInput` (today only `{hint}`), kept raw.
 */
@Serializable
data class AvailableCommand(
    val name: String,
    val description: String = "",
    val input: JsonElement? = null,
    @SerialName("_meta") val meta: JsonElement? = null,
) {
    /** What the command expects after its name (`UnstructuredCommandInput.hint`), when the agent says. */
    val hint: String? get() = (input as? JsonObject)?.string("hint")?.trim()?.takeIf { it.isNotEmpty() }
}

internal object ContentBlockSerializer :
    JsonTreeSerializer<ContentBlock>("dev.usetroupe.android.core.model.ContentBlock") {
    override fun fromJson(element: JsonElement, json: Json): ContentBlock {
        val obj = element.asObject("content block")
        return when (obj.string("type")) {
            "text" -> json.decodeFromJsonElement(ContentBlock.Text.serializer(), obj)
            "image" -> json.decodeFromJsonElement(ContentBlock.Image.serializer(), obj)
            "audio" -> json.decodeFromJsonElement(ContentBlock.Audio.serializer(), obj)
            "resource_link" -> json.decodeFromJsonElement(ContentBlock.ResourceLink.serializer(), obj)
            "resource" -> json.decodeFromJsonElement(ContentBlock.Resource.serializer(), obj)
            else -> ContentBlock.Unknown(obj)
        }
    }

    override fun toJson(value: ContentBlock, json: Json): JsonElement = when (value) {
        is ContentBlock.Text -> tagged(json, "text", ContentBlock.Text.serializer(), value)
        is ContentBlock.Image -> tagged(json, "image", ContentBlock.Image.serializer(), value)
        is ContentBlock.Audio -> tagged(json, "audio", ContentBlock.Audio.serializer(), value)
        is ContentBlock.ResourceLink -> tagged(json, "resource_link", ContentBlock.ResourceLink.serializer(), value)
        is ContentBlock.Resource -> tagged(json, "resource", ContentBlock.Resource.serializer(), value)
        is ContentBlock.Unknown -> value.raw
    }
}

internal fun <T> tagged(json: Json, tag: String, serializer: KSerializer<T>, value: T): JsonElement =
    json.encodeToJsonElement(serializer, value).withTag(tag)

/** A file a tool call touches (ACP `ToolCallLocation`). */
@Serializable
data class ToolCallLocation(val path: String, val line: Int? = null)

/**
 * ACP `ToolCall` (`tool_call.rs`): a new card keyed by [toolCallId].
 * Absent [kind] means [ToolKind.Other]; absent [status] means [ToolCallStatus.Pending].
 */
@Serializable
data class ToolCall(
    val toolCallId: String,
    val title: String,
    val kind: ToolKind? = null,
    val status: ToolCallStatus? = null,
    val content: List<ToolCallContent>? = null,
    val locations: List<ToolCallLocation>? = null,
    val rawInput: JsonElement? = null,
    val rawOutput: JsonElement? = null,
    @SerialName("_meta") val meta: JsonElement? = null,
) {
    val effectiveKind: ToolKind get() = kind ?: ToolKind.Other
    val effectiveStatus: ToolCallStatus get() = status ?: ToolCallStatus.Pending
}

/**
 * ACP `ToolCallUpdate`: every field but the id is optional and absent means "no change";
 * [content] replaces the whole list. [toolCallId] is `null` only on the `toolCall` of a host
 * browser-consent permission ticket (`src-tauri/src/acp/host_ticket.rs`).
 */
@Serializable
data class ToolCallUpdate(
    val toolCallId: String? = null,
    val kind: ToolKind? = null,
    val status: ToolCallStatus? = null,
    val title: String? = null,
    val content: List<ToolCallContent>? = null,
    val locations: List<ToolCallLocation>? = null,
    val rawInput: JsonElement? = null,
    val rawOutput: JsonElement? = null,
    @SerialName("_meta") val meta: JsonElement? = null,
)

/** ACP `ToolCallContent`, tagged by `type`. Live events carry no diff stat: compute it from the texts. */
@Serializable(with = ToolCallContentSerializer::class)
sealed interface ToolCallContent {
    @Serializable
    data class Content(
        val content: ContentBlock,
        @SerialName("_meta") val meta: JsonElement? = null,
    ) : ToolCallContent

    /** A file edit; absent [oldText] means a new file. */
    @Serializable
    data class Diff(
        val path: String,
        val oldText: String? = null,
        val newText: String,
        @SerialName("_meta") val meta: JsonElement? = null,
    ) : ToolCallContent

    @Serializable
    data class Terminal(
        val terminalId: String,
        @SerialName("_meta") val meta: JsonElement? = null,
    ) : ToolCallContent

    data class Unknown(val raw: JsonObject) : ToolCallContent
}

internal object ToolCallContentSerializer :
    JsonTreeSerializer<ToolCallContent>("dev.usetroupe.android.core.model.ToolCallContent") {
    override fun fromJson(element: JsonElement, json: Json): ToolCallContent {
        val obj = element.asObject("tool call content")
        return when (obj.string("type")) {
            "content" -> json.decodeFromJsonElement(ToolCallContent.Content.serializer(), obj)
            "diff" -> json.decodeFromJsonElement(ToolCallContent.Diff.serializer(), obj)
            "terminal" -> json.decodeFromJsonElement(ToolCallContent.Terminal.serializer(), obj)
            else -> ToolCallContent.Unknown(obj)
        }
    }

    override fun toJson(value: ToolCallContent, json: Json): JsonElement = when (value) {
        is ToolCallContent.Content -> tagged(json, "content", ToolCallContent.Content.serializer(), value)
        is ToolCallContent.Diff -> tagged(json, "diff", ToolCallContent.Diff.serializer(), value)
        is ToolCallContent.Terminal -> tagged(json, "terminal", ToolCallContent.Terminal.serializer(), value)
        is ToolCallContent.Unknown -> value.raw
    }
}

/** ACP `Plan`: newest wins, empty [entries] clears it (`plan.rs`). */
@Serializable
data class Plan(
    val entries: List<PlanEntry>,
    @SerialName("_meta") val meta: JsonElement? = null,
)

@Serializable
data class PlanEntry(
    val content: String,
    val priority: PlanEntryPriority,
    val status: PlanEntryStatus,
    @SerialName("_meta") val meta: JsonElement? = null,
)

/** ACP `PermissionOption` (`client.rs`). */
@Serializable
data class PermissionOption(
    val optionId: String,
    val name: String,
    val kind: PermissionOptionKind,
    @SerialName("_meta") val meta: JsonElement? = null,
)

/** ACP `SessionModeState` (`agent.rs`). */
@Serializable
data class SessionModeState(
    val currentModeId: String,
    val availableModes: List<SessionMode>,
    @SerialName("_meta") val meta: JsonElement? = null,
)

@Serializable
data class SessionMode(
    val id: String,
    val name: String,
    val description: String? = null,
    @SerialName("_meta") val meta: JsonElement? = null,
)

/**
 * Troupe's model picker view (`src-tauri/src/acp/events.rs` `SessionModelState`), derived
 * by the host from the `category: "model"` config option.
 */
@Serializable
data class SessionModelState(val currentModelId: String, val availableModels: List<SessionModel>)

@Serializable
data class SessionModel(val modelId: String, val name: String, val description: String? = null)

/**
 * ACP `SessionConfigOption` (`agent.rs`). [type] is `select` (a string [currentValue] and
 * [options]) or `boolean` (a boolean [currentValue], no options); other types may follow.
 */
@Serializable
data class SessionConfigOption(
    val id: String,
    val name: String,
    val description: String? = null,
    val category: ConfigOptionCategory? = null,
    val type: String,
    val currentValue: JsonElement,
    val options: List<ConfigSelectEntry>? = null,
    @SerialName("_meta") val meta: JsonElement? = null,
) {
    /** Every selectable option, groups flattened. */
    val flatOptions: List<ConfigSelectEntry.Option>
        get() = options.orEmpty().flatMap {
            when (it) {
                is ConfigSelectEntry.Option -> listOf(it)
                is ConfigSelectEntry.Group -> it.options
            }
        }

    companion object {
        const val TYPE_SELECT: String = "select"
        const val TYPE_BOOLEAN: String = "boolean"
    }
}

/** A `select` option entry: a flat option or a group of options, told apart by a `group` key. */
@Serializable(with = ConfigSelectEntrySerializer::class)
sealed interface ConfigSelectEntry {
    @Serializable
    data class Option(
        val value: String,
        val name: String,
        val description: String? = null,
        @SerialName("_meta") val meta: JsonElement? = null,
    ) : ConfigSelectEntry

    @Serializable
    data class Group(
        val group: String,
        val name: String,
        val options: List<Option>,
        @SerialName("_meta") val meta: JsonElement? = null,
    ) : ConfigSelectEntry
}

internal object ConfigSelectEntrySerializer :
    JsonTreeSerializer<ConfigSelectEntry>("dev.usetroupe.android.core.model.ConfigSelectEntry") {
    override fun fromJson(element: JsonElement, json: Json): ConfigSelectEntry {
        val obj = element.asObject("config option entry")
        return if ("group" in obj) {
            json.decodeFromJsonElement(ConfigSelectEntry.Group.serializer(), obj)
        } else {
            json.decodeFromJsonElement(ConfigSelectEntry.Option.serializer(), obj)
        }
    }

    override fun toJson(value: ConfigSelectEntry, json: Json): JsonElement = when (value) {
        is ConfigSelectEntry.Option -> json.encodeToJsonElement(ConfigSelectEntry.Option.serializer(), value)
        is ConfigSelectEntry.Group -> json.encodeToJsonElement(ConfigSelectEntry.Group.serializer(), value)
    }
}
