package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.domain.failureLabel
import dev.usetroupe.android.core.data.domain.okOrNull
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.model.CatalogItem
import dev.usetroupe.android.core.model.CatalogReason
import dev.usetroupe.android.core.model.Connector
import dev.usetroupe.android.core.model.ConnectorLaunch
import dev.usetroupe.android.core.model.ConnectorTransport
import dev.usetroupe.android.core.model.ConnectorValue
import dev.usetroupe.android.core.model.InstallCancelPayload
import dev.usetroupe.android.core.model.InstallChoice
import dev.usetroupe.android.core.model.InstallCommitPayload
import dev.usetroupe.android.core.model.InstallCommitReply
import dev.usetroupe.android.core.model.InstallDescribePayload
import dev.usetroupe.android.core.model.InstallForm
import dev.usetroupe.android.core.model.InstallPlan
import dev.usetroupe.android.core.model.InstallPlanPayload
import dev.usetroupe.android.core.model.InstallSlot
import dev.usetroupe.android.core.model.InstallSource
import dev.usetroupe.android.core.model.WsMethods
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** The catalog item an install is about. */
data class InstallTarget(val name: String, val version: String, val title: String, val choice: InstallChoice) {
    companion object {
        /** Null when the catalog offers no way to install [item]. */
        fun of(item: CatalogItem): InstallTarget? = item.defaultOption?.let { InstallTarget(item.name, item.version, item.label, it) }
    }
}

/** Why an install stopped. */
sealed interface InstallFailure {
    /** This computer cannot run it, and why. */
    data class Unsupported(val reason: CatalogReason) : InstallFailure

    /** The computer refused or did not answer; codes are in [InstallCodes] and [dev.usetroupe.android.core.data.workspace.WorkspaceCodes]. */
    data class Host(val code: String, val message: String) : InstallFailure

    /** Approved, but it did not get into the list. */
    data class Save(val message: String?) : InstallFailure
}

/** The refusals of an install (`mcp-install.types.ts` `MCP_INSTALL_ERROR_CODES`). */
object InstallCodes {
    /** The catalog no longer lists this version. Starting over fails the same way. */
    const val NOT_LISTED = "MCP_CATALOG_NOT_FOUND"
    const val PLAN_NOT_FOUND = "MCP_PLAN_NOT_FOUND"
    const val PLAN_CONSUMED = "MCP_PLAN_CONSUMED"
    const val PLAN_EXPIRED = "MCP_PLAN_EXPIRED"
    const val PLAN_MISMATCH = "MCP_PLAN_MISMATCH"
    const val PLAN_WRONG_CALLER = "MCP_PLAN_WRONG_CALLER"
    const val PLAN_LIMIT = "MCP_PLAN_LIMIT"

    /** A field is not right; the message says which. */
    const val INVALID = "VALIDATION_ERROR"
}

/**
 * Where an install from the catalog stands. The two states that wait for an answer are no data
 * classes: each is one try, so a late answer to an earlier one does not touch the next.
 */
sealed interface InstallState {
    data object Idle : InstallState

    /** The states that belong to one item. */
    sealed interface For : InstallState {
        val target: InstallTarget
    }

    /** Asking what it needs. */
    class Describing(override val target: InstallTarget) : For

    /** The reader fills in the fields. [missing] are the blank ones after a try, [error] the computer's words about one. */
    data class Form(
        override val target: InstallTarget,
        val form: InstallForm,
        val values: InstallValues,
        val missing: Set<String> = emptySet(),
        val error: String? = null,
    ) : For

    /** Asking for the review. */
    class Preparing(override val target: InstallTarget, val form: InstallForm, val values: InstallValues) : For

    /** The reader checks what will run (`plan.consentView`) and approves it. */
    data class Review(
        override val target: InstallTarget,
        val form: InstallForm,
        val values: InstallValues,
        val plan: InstallPlan,
    ) : For

    /** Approved. It cannot be dismissed until it ends. */
    data class Installing(override val target: InstallTarget) : For

    /** In the list and on. Ask `ConnectorServices.check` for its status and tools. */
    data class Done(override val target: InstallTarget, val connector: Connector) : For

    data class Failed(override val target: InstallTarget, val failure: InstallFailure) : For {
        val canStartOver: Boolean get() = (failure as? InstallFailure.Host)?.code != InstallCodes.NOT_LISTED
    }
}

/**
 * Installs one connector from the catalog, the way the web app does (`use-mcp-catalog-install.ts`):
 * the computer says what to fill in, then exactly what it will run, and gives the approved entry
 * back, which goes into the list like any other change. A review belongs to this connection: after a
 * reconnect the computer no longer knows it, and the install starts over.
 *
 * Every function returns at once and [state] tells the rest. One that does not fit the state does
 * nothing, so a second tap is harmless.
 */
class ConnectorInstall(
    private val link: HostLink,
    private val connectors: ConnectorsRepository,
    private val scope: CoroutineScope,
) {
    private val _state = MutableStateFlow<InstallState>(InstallState.Idle)
    val state: StateFlow<InstallState> = _state.asStateFlow()

    fun start(target: InstallTarget) {
        if (state.value == InstallState.Idle) describe(InstallState.Idle, target)
    }

    fun change(fieldId: String, value: String) {
        val form = state.value as? InstallState.Form ?: return
        _state.compareAndSet(form, form.copy(values = form.values.with(fieldId, value), missing = form.missing - fieldId))
    }

    /** From the form to the review; a blank required field keeps the form open. */
    fun submit() {
        val form = state.value as? InstallState.Form ?: return
        val missing = form.values.missing()
        if (missing.isNotEmpty()) {
            _state.compareAndSet(form, form.copy(missing = missing, error = null))
        } else {
            plan(form, InstallState.Preparing(form.target, form.form, form.values))
        }
    }

    /** Back from the review to the form with what was typed. */
    fun back() {
        val review = state.value as? InstallState.Review ?: return
        if (review.form.fields.isEmpty()) return
        if (_state.compareAndSet(review, InstallState.Form(review.target, review.form, review.values))) cancel(review.plan)
    }

    fun approve() {
        val review = state.value as? InstallState.Review ?: return
        val installing = InstallState.Installing(review.target)
        if (_state.compareAndSet(review, installing)) scope.launch { _state.compareAndSet(installing, install(review)) }
    }

    /** Leaves the install. Not while it is being saved. */
    fun dismiss() {
        val current = state.value
        if (current is InstallState.Installing || !_state.compareAndSet(current, InstallState.Idle)) return
        if (current is InstallState.Review) cancel(current.plan)
    }

    fun startOver() {
        val failed = state.value as? InstallState.Failed ?: return
        if (failed.canStartOver) describe(failed, failed.target)
    }

    private fun describe(from: InstallState, target: InstallTarget) {
        val asking = InstallState.Describing(target)
        if (!_state.compareAndSet(from, asking)) return
        scope.launch {
            val answer = link.request(WsMethods.DescribeMcpInstall, InstallDescribePayload(target.source(), target.choice)).answer()
            val form = when (answer) {
                is WorkspaceResult.Failed -> return@launch fail(asking, InstallFailure.Host(answer.code, answer.message))
                is WorkspaceResult.Ok -> answer.value.form
                    ?: return@launch fail(asking, InstallFailure.Unsupported(answer.value.reason ?: UNKNOWN_REASON))
            }
            val values = InstallValues.of(form.fields)
            if (form.fields.isEmpty()) {
                plan(asking, InstallState.Preparing(target, form, values))
            } else {
                _state.compareAndSet(asking, InstallState.Form(target, form, values))
            }
        }
    }

    private fun plan(from: InstallState, preparing: InstallState.Preparing) {
        if (!_state.compareAndSet(from, preparing)) return
        val target = preparing.target
        val form = preparing.form
        val values = preparing.values
        scope.launch {
            val answer = link.request(WsMethods.PlanMcpInstall, InstallPlanPayload(target.source(), target.choice, values.inputs())).answer()
            when {
                answer is WorkspaceResult.Failed && answer.code == InstallCodes.INVALID && form.fields.isNotEmpty() ->
                    _state.compareAndSet(preparing, InstallState.Form(target, form, values, error = answer.message))
                answer is WorkspaceResult.Failed -> fail(preparing, InstallFailure.Host(answer.code, answer.message))
                answer is WorkspaceResult.Ok -> {
                    val plan = answer.value.plan
                        ?: return@launch fail(preparing, InstallFailure.Unsupported(answer.value.reason ?: UNKNOWN_REASON))
                    // Dismissed while the computer worked on it: nobody will approve this one.
                    if (!_state.compareAndSet(preparing, InstallState.Review(target, form, values, plan))) cancel(plan)
                }
            }
        }
    }

    private suspend fun install(review: InstallState.Review): InstallState {
        val (target, form, values, plan) = review
        val commit = InstallCommitPayload(plan.planId, plan.launchDigest, values.secrets())
        return when (val answer = link.request(WsMethods.CommitMcpInstall, commit).answer()) {
            is WorkspaceResult.Ok -> save(target, answer.value)
            is WorkspaceResult.Failed -> {
                cancel(plan)
                if (answer.code == InstallCodes.INVALID && form.fields.isNotEmpty()) {
                    InstallState.Form(target, form, values, error = answer.message)
                } else {
                    InstallState.Failed(target, InstallFailure.Host(answer.code, answer.message))
                }
            }
        }
    }

    private suspend fun save(target: InstallTarget, approved: InstallCommitReply): InstallState =
        when (val saved = connectors.install(target, approved::connector)) {
            is ConnectorSave.Saved -> saved.connector?.let { InstallState.Done(target, it) }
                ?: InstallState.Failed(target, InstallFailure.Save(null))
            ConnectorSave.Gone, ConnectorSave.Changed -> InstallState.Failed(target, InstallFailure.Save(null))
            is ConnectorSave.Failed -> InstallState.Failed(target, InstallFailure.Save(saved.message))
        }

    private fun fail(from: InstallState.For, failure: InstallFailure) {
        _state.compareAndSet(from, InstallState.Failed(from.target, failure))
    }

    private fun cancel(plan: InstallPlan) {
        scope.launch {
            val reply = link.request(WsMethods.CancelMcpInstall, InstallCancelPayload(plan.planId))
            if (reply.okOrNull() == null) DataLog.warn("cancel_mcp_install failed: ${reply.failureLabel()}")
        }
    }

    private fun InstallTarget.source() = InstallSource(name, version)

    private companion object {
        val UNKNOWN_REASON = CatalogReason(code = "unsupported")
    }
}

/** The list entry of an approved install (`acp-mcp-persistence.ts` `catalogInstallEntry`), with a name no other one has. */
internal fun InstallCommitReply.connector(id: String, taken: Set<String>): Connector? {
    val from = provenance ?: return null
    fun values(slots: List<InstallSlot>, kind: String): List<ConnectorValue>? = slots.map { slot ->
        ConnectorValue(slot.name, secrets.firstOrNull { it.slot == kind && it.name == slot.name }?.value ?: return null)
    }
    val launch = if (config.transport == ConnectorTransport.Stdio.wire) {
        ConnectorLaunch.Command(config.command ?: return null, config.args, values(config.env, "env") ?: return null)
    } else {
        ConnectorLaunch.Remote(
            url = config.url ?: return null,
            headers = values(config.headers, "header") ?: return null,
            sse = config.transport == ConnectorTransport.Sse.wire,
        )
    }
    val catalog: JsonObject = buildJsonObject {
        put("source", "mcp-registry")
        put("name", from.name)
        put("version", from.version)
        put("kind", from.kind)
        put("index", from.index)
        if (from.repositoryId == null) put("repositoryId", JsonNull) else put("repositoryId", from.repositoryId)
        put("launchDigest", launchDigest)
    }
    val free = if (name !in taken) name else generateSequence(2) { it + 1 }.map { "$name-$it" }.first { it !in taken }
    return Connector.create(id, free, launch, catalog)
}
