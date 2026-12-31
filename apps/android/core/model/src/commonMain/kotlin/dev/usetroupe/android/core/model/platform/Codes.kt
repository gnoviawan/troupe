package dev.usetroupe.android.core.model.platform

import kotlin.uuid.Uuid
import okio.ByteString.Companion.decodeBase64
import okio.ByteString.Companion.toByteString

/** A random UUID: 36 characters, lowercase. */
fun randomUuid(): String = Uuid.random().toString()

/** The same UUID for the same [name]: `java.util.UUID.nameUUIDFromBytes`. */
fun nameUuid(name: ByteArray): String {
    val bytes = name.toByteString().md5().toByteArray()
    bytes[6] = (bytes[6].toInt() and 0x0f or 0x30).toByte()
    bytes[8] = (bytes[8].toInt() and 0x3f or 0x80).toByte()
    return Uuid.fromByteArray(bytes).toString()
}

/** The SHA-256 of [bytes] in lowercase hex. */
fun sha256Hex(bytes: ByteArray): String = bytes.toByteString().sha256().hex()

/** Base64 as mail and `data:` URLs carry it: line breaks and other foreign characters count for nothing, and so does missing padding. Null when it is broken. */
fun decodeLooseBase64(text: String): ByteArray? =
    text.filter { it in 'A'..'Z' || it in 'a'..'z' || it in '0'..'9' || it == '+' || it == '/' || it == '=' }.decodeBase64()?.toByteArray()
