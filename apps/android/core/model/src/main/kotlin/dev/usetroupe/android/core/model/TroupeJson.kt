package dev.usetroupe.android.core.model

import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerializationException
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.descriptors.buildClassSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonDecoder
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonEncoder
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** The `/ws` protocol version this model speaks (`crates/troupe-protocol/src/version.rs`). Exact match only. */
const val WS_PROTOCOL_VERSION: Int = 7

/** The signed device payload version of `authenticate` (`src-tauri/src/web/ws/relay/conn.rs`). */
const val DEVICE_AUTH_VERSION: Int = 2

/**
 * The JSON configuration for every `/ws` payload.
 *
 * Payload keys are camelCase and match the Kotlin property names; envelope keys are
 * snake_case and are written by [WsCodec] by hand. Unknown keys are ignored, an absent
 * optional field decodes to `null`, and `null` or default-valued fields are not written,
 * so a decoded payload re-encodes to the same keys the host sent.
 */
@OptIn(ExperimentalSerializationApi::class)
val TroupeJson: Json = Json {
    ignoreUnknownKeys = true
    explicitNulls = false
    encodeDefaults = false
    coerceInputValues = true
}

/**
 * A serializer that reads and writes a JSON tree: the base for the unions the host
 * writes without a class discriminator kotlinx understands (untagged unions, `type`
 * tags with an open set of values, tri-state fields).
 */
internal abstract class JsonTreeSerializer<T>(serialName: String) : KSerializer<T> {
    final override val descriptor: SerialDescriptor = buildClassSerialDescriptor(serialName)

    final override fun deserialize(decoder: Decoder): T {
        val input = decoder as? JsonDecoder
            ?: throw SerializationException("${descriptor.serialName} reads JSON only")
        return fromJson(input.decodeJsonElement(), input.json)
    }

    final override fun serialize(encoder: Encoder, value: T) {
        val output = encoder as? JsonEncoder
            ?: throw SerializationException("${descriptor.serialName} writes JSON only")
        output.encodeJsonElement(toJson(value, output.json))
    }

    abstract fun fromJson(element: JsonElement, json: Json): T

    abstract fun toJson(value: T, json: Json): JsonElement
}

internal fun JsonElement.asObject(what: String): JsonObject =
    this as? JsonObject ?: throw SerializationException("$what is not a JSON object")

internal fun JsonObject.string(key: String): String? =
    (this[key] as? JsonPrimitive)?.takeIf { it.isString }?.content

/** [this] with `type` set to [tag], for a tagged union variant whose class has no `type` field. */
internal fun JsonElement.withTag(tag: String, key: String = "type"): JsonObject =
    JsonObject(linkedMapOf<String, JsonElement>(key to JsonPrimitive(tag)) + asObject("tagged variant"))
