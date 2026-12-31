package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.cards.words

/*
 * Props as a drawing reads them. A prop that may be bound to a `$name` is read with
 * `page.value`, `page.flag` or `field` instead.
 */

/** [prop] as text; empty when it is absent or has none. */
internal fun CardElement.text(prop: String): String = this[prop]?.words().orEmpty()

/** [prop] as a finite number. */
internal fun CardElement.number(prop: String): Double? = (this[prop] as? CardValue.Num)?.value?.takeIf(Double::isFinite)

internal fun CardElement.on(prop: String): Boolean = this[prop] == CardValue.Bool(true)

internal fun CardElement.items(prop: String): List<CardValue> = (this[prop] as? CardValue.Items)?.items.orEmpty()

/** A prop that counts 4 dp steps. */
internal fun CardElement.space(prop: String): Dp? = number(prop)?.let { (it * 4).coerceIn(0.0, 64.0).dp }

/** What a component holds: its `children`, with the lists that `@Each` left among them opened up. */
internal val CardElement.children: List<CardValue> get() = opened(items("children"))

internal fun opened(values: List<CardValue>, depth: Int = 0): List<CardValue> = values.flatMap {
    if (it is CardValue.Items && depth < 4) opened(it.items, depth + 1) else listOf(it)
}

/** Whether [value] is as wide as what it holds, wherever it stands. */
internal fun hugs(value: CardValue): Boolean = value is CardElement && when (value.name) {
    "Badge", "IconButton", "Icon", "Link", "Popover", "SegmentedControl" -> true
    "Button" -> !value.on("block")
    else -> false
}
