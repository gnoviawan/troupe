package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ElicitationAsk
import dev.usetroupe.android.core.data.domain.ElicitationCard
import dev.usetroupe.android.core.data.domain.FormField
import dev.usetroupe.android.core.data.domain.FormFieldKind
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ElicitationOption
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.feature.chat.composer.ElicitationEvent
import dev.usetroupe.android.feature.chat.composer.FieldKind
import dev.usetroupe.android.feature.chat.composer.reduce
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** An MCP elicitation maps onto the composer's form card, and its answers go back typed per field (`ElicitationPrompt.tsx`). */
class ElicitationMappingTest {
    private fun card(vararg fields: FormField) = ElicitationCard(
        requestId = "elicit-1",
        sessionId = SessionId("sess-1"),
        agentId = AgentId("agent-1"),
        message = "The GitHub connector needs a token",
        ask = ElicitationAsk.Form(fields.toList(), allowOther = false),
    )

    private val form = ChatMapping.elicitation(
        card(
            FormField("token", FormFieldKind.Text, required = true, title = "Personal access token"),
            FormField("retries", FormFieldKind.Integer, required = false),
            FormField("ratio", FormFieldKind.Number, required = false),
            FormField("draft", FormFieldKind.Bool, required = true),
            FormField("base", FormFieldKind.Choice, required = false, options = listOf(ElicitationOption("main", "main"), ElicitationOption("dev", "dev"))),
            FormField("labels", FormFieldKind.MultiChoice, required = false, options = listOf(ElicitationOption("bug", "Bug"), ElicitationOption("ui", "UI"))),
            FormField("mystery", FormFieldKind.Unknown, required = false),
        ),
    )

    @Test
    fun fieldsKeepTheirLabelsAndAnUnknownKindIsText() {
        assertEquals("Personal access token", form.fields[0].label)
        assertEquals("retries", form.fields[1].label)
        assertEquals(FieldKind.Text, form.fields.last().kind)
        assertEquals(listOf("main", "dev"), form.fields[4].options.map { it.value })
    }

    @Test
    fun aRequiredFieldBlocksSaveUntilAnswered() {
        assertFalse(form.canSave)
        assertTrue(form.reduce(ElicitationEvent.SetText("token", "ghp_1")).canSave)
    }

    @Test
    fun aNumberThatDoesNotParseBlocksSave() {
        val typed = form.reduce(ElicitationEvent.SetText("token", "ghp_1")).reduce(ElicitationEvent.SetText("retries", "2.5"))
        assertFalse(typed.canSave)
        assertEquals("Enter a whole number", typed.fieldError(typed.fields[1]))
    }

    @Test
    fun theContentIsTypedPerFieldAndLeavesOutUnansweredOptionals() {
        val filled = form
            .reduce(ElicitationEvent.SetText("token", " ghp_1 "))
            .reduce(ElicitationEvent.SetText("retries", "3"))
            .reduce(ElicitationEvent.Pick("base", "dev"))
            .reduce(ElicitationEvent.Pick("labels", "bug"))
            .reduce(ElicitationEvent.Pick("labels", "ui"))
            .reduce(ElicitationEvent.Pick("labels", "bug"))
        val content = ChatMapping.elicitationContent(filled)
        assertEquals(
            JsonObject(
                mapOf(
                    "token" to JsonPrimitive("ghp_1"),
                    "retries" to JsonPrimitive(3L),
                    "draft" to JsonPrimitive(false),
                    "base" to JsonPrimitive("dev"),
                    "labels" to JsonArray(listOf(JsonPrimitive("ui"))),
                ),
            ),
            content,
        )
        assertNull(content["ratio"])
    }

    @Test
    fun aUrlRequestHasNoFields() {
        val url = ChatMapping.elicitation(card().copy(ask = ElicitationAsk.Url("https://github.com/login/device")))
        assertEquals("https://github.com/login/device", url.url)
        assertTrue(url.fields.isEmpty())
    }
}
