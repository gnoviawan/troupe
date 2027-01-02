package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.model.InstallField

/**
 * What the reader typed into an install form, by field id. A secret goes out only with the
 * approval, everything else with the request for a review. Nothing it holds is ever printed.
 */
class InstallValues private constructor(private val fields: List<InstallField>, private val values: Map<String, String>) {
    operator fun get(fieldId: String): String = values[fieldId].orEmpty()

    fun with(fieldId: String, value: String): InstallValues = InstallValues(fields, values + (fieldId to value))

    /** The required fields that are blank: every one, or only those a review needs. */
    fun missing(secretsToo: Boolean = true): Set<String> =
        fields.filter { it.isRequired && (secretsToo || !it.isSecret) && get(it.id).isBlank() }.mapTo(LinkedHashSet()) { it.id }

    /** Whether [other] asks for the same review: then an approval of it still holds. */
    fun sameReviewAs(other: InstallValues): Boolean = inputs() == other.inputs()

    internal fun inputs(): Map<String, String> = fields.filterNot { it.isSecret }.associate { it.id to get(it.id) }

    internal fun secrets(): Map<String, String> = fields.filter { it.isSecret }.associate { it.id to get(it.id) }

    override fun equals(other: Any?): Boolean = other is InstallValues && other.fields == fields && other.values == values

    override fun hashCode(): Int = values.hashCode()

    override fun toString(): String = "InstallValues(${fields.map { it.id }})"

    companion object {
        /** The form as it opens: the defaults, and `true` or `false` for a switch. */
        fun of(fields: List<InstallField>): InstallValues = InstallValues(
            fields,
            fields.associate { field ->
                field.id to if (field.format == "boolean") {
                    (field.initial?.trim()?.lowercase() == "true").toString()
                } else {
                    field.initial.orEmpty()
                }
            },
        )
    }
}
