package dev.usetroupe.android.feature.chat.composer

/**
 * [names] as they are drawn next to an effort: without the last word when that is one of the model's own levels,
 * which [levels] has at the same place, since "GLM-5.2 High" with the effort Low reads as two efforts. A level of
 * another model is a part of the name, as in "Qwen3.7 Max". A name that another model of the list would then share
 * stays whole.
 */
fun drawnModelNames(names: List<String>, levels: List<Collection<String>>): List<String> {
    val short = names.zip(levels) { name, own ->
        own.filter { it.isNotBlank() }.map { " $it" }.sortedByDescending { it.length }
            .firstOrNull { name.endsWith(it, ignoreCase = true) }?.let { name.dropLast(it.length).trimEnd() }?.ifEmpty { null } ?: name
    }
    val whole = names.toSet()
    val shared = short.groupingBy { it }.eachCount().filterValues { it > 1 }.keys
    return names.indices.map { i -> if (short[i] in shared || short[i] in whole) names[i] else short[i] }
}
