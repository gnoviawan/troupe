package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.model.ConnectorLaunch

private const val HIDDEN = "••••"
private val WEB = Regex("^https?://(?:[^/?#\\s]*@)?([^/?#\\s]+)", RegexOption.IGNORE_CASE)

/** The computer a web address names, with its port. A path or a query can hold a key, so they stay out. */
fun hostOf(url: String): String = WEB.find(url)?.groupValues?.get(1)?.lowercase() ?: "web address"

/** Where a connector points, in one short line that never holds a secret: `mcp.linear.app` or `npx notes-mcp`. */
fun ConnectorLaunch.shortAddress(): String = when (this) {
    is ConnectorLaunch.Remote -> hostOf(url)
    is ConnectorLaunch.Command -> {
        val program = command.substringAfterLast('/').substringAfterLast('\\')
        val what = args.withIndex().firstOrNull { (at, arg) -> !arg.startsWith("-") && (at == 0 || args[at - 1] in FLAGS_ALONE) }?.value
        listOfNotNull(program, what?.takeUnless { "://" in it || "=" in it }?.let(::fileName)).joinToString(" ")
    }
}

/** The command as it runs, one argument on each line, without the values that look like a key. */
fun ConnectorLaunch.Command.shownLines(): List<String> = buildList {
    add(command)
    args.forEachIndexed { at, arg ->
        val before = args.getOrNull(at - 1)
        add(if (before != null && before.startsWith("-") && "=" !in before && before.namesSecret()) HIDDEN else arg.withoutSecret())
    }
}

/** `npx -y pkg`: these take no value, so what comes next is the thing that runs. */
private val FLAGS_ALONE = setOf("-y", "--yes", "-q", "--quiet")
private val SECRET_NAME = Regex("key|token|secret|passw|auth|credential|bearer", RegexOption.IGNORE_CASE)
private val USER_INFO = Regex("(://)[^/?#\\s@]+@")

private fun String.namesSecret() = SECRET_NAME.containsMatchIn(this)

private fun String.withoutSecret(): String {
    val name = substringBefore('=', missingDelimiterValue = "")
    if (name.isNotEmpty() && "://" !in name && name.namesSecret()) return "$name=$HIDDEN"
    val quiet = replace(USER_INFO, "$1$HIDDEN@")
    val query = quiet.indexOf('?')
    return if ("://" in quiet && query >= 0) quiet.substring(0, query + 1) + HIDDEN else quiet
}

private fun fileName(arg: String): String = if (arg.startsWith("/") || arg.startsWith("~") || '\\' in arg) arg.substringAfterLast('/').substringAfterLast('\\') else arg
