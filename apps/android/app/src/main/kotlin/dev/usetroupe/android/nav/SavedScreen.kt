package dev.usetroupe.android.nav

import java.net.URLDecoder
import java.net.URLEncoder

/** How one screen is saved: its [name], or `name:argument` for a screen that shows one thing of many. */
internal class SavedScreen<R : Route>(
    val name: String,
    val type: Class<R>,
    private val write: (R) -> String?,
    private val read: (argument: String?) -> R?,
) {
    /** Null when [route] is not this screen. */
    fun encode(route: Route): String? = if (type.isInstance(route)) type.cast(route)?.let(write) else null

    fun decode(argument: String?): R? = read(argument)
}

/** A screen there is one of. */
internal inline fun <reified R : Route> screen(name: String, route: R): SavedScreen<R> =
    SavedScreen(name, R::class.java, { name }, { argument -> route.takeIf { argument == null } })

/** A screen that shows one thing: [write] names the thing (null: another form saves it), [read] finds it again. */
internal inline fun <reified R : Route> screen(
    name: String,
    noinline write: (R) -> String?,
    noinline read: (String) -> R?,
): SavedScreen<R> =
    SavedScreen(name, R::class.java, { route -> write(route)?.let { "$name:$it" } }, { argument -> argument?.let(read) })

/** Ids and paths may hold any character, so each part is URL-encoded around the `|`. */
internal fun parts(vararg values: String): String = values.joinToString("|") { URLEncoder.encode(it, "UTF-8") }

internal fun split(value: String, count: Int): List<String>? =
    value.split('|').takeIf { it.size == count }?.map { URLDecoder.decode(it, "UTF-8") }
