package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.design.AgentLogoSpec

/** What the drawn sheets hold (`b-*` of the mockup): the agents with their models, and what each of them can be set to. */
internal object ModelSheetFakes {
    private val templates = mapOf("claude" to "claude-acp", "codex" to "codex-acp", "cursor" to "cursor", "devin" to "devin", "gemini" to "gemini", "opencode" to "opencode")
    private val names = mapOf("claude" to "Claude Code", "codex" to "Codex", "cursor" to "Cursor", "devin" to "Devin", "gemini" to "Gemini CLI", "opencode" to "OpenCode")

    val agents: List<AgentChoice> =
        names.map { (id, name) -> AgentChoice(id, name, logo = AgentLogoSpec(templateId = templates.getValue(id))) } + AgentChoice("goose", "Goose", AgentGroup.Setup, pickable = true)

    fun choice(id: String, label: String, value: String, vararg names: String) = AgentOption.Choice(id, label, value, names.map { OptionChoice(it.lowercase(), it) })

    fun effort(value: String, vararg names: String) = choice("effort", "Effort", value, *names)

    private val recent = listOf(
        RecentPick("devin", "SWE-2.1", "SWE-2.1", OptionChoice("high", "High")),
        RecentPick("claude", "Opus 5.6", "Opus 5.6", OptionChoice("high", "High")),
        RecentPick("codex", "GPT-6.3 Astra", "GPT-6.3 Astra", OptionChoice("medium", "Medium")),
        RecentPick("claude", "Haiku 5.5", "Haiku 5.5", OptionChoice("low", "Low")),
        RecentPick("opencode", "DeepSeek V4.1 Flash", "DeepSeek V4.1 Flash", OptionChoice("max", "Max")),
    )

    private fun of(
        agent: String,
        current: String,
        settings: ModelSettings,
        models: List<String>,
        last: Map<String, String> = emptyMap(),
        hasSettings: (String) -> Boolean? = { true },
    ) = ModelPickerState(
        agentId = agent,
        agentName = names.getValue(agent),
        label = current,
        agents = agents,
        models = ModelListState.Loaded(models.map { ModelChoice(it, it, lastEffort = last[it], hasSettings = hasSettings(it)) }, current),
        settings = settings,
        recent = recent,
        sheetOpen = true,
    )

    private val pairs = listOf("Opus 5.5", "Opus 5.6", "Fable 5.2", "Sonnet 5.6", "GPT-6.3 Astra", "GPT-6.2 Sol", "Gemini 4 Neon").flatMap { a -> listOf("Haiku 5.5", "GLM-5.2", "SWE-2 Flash").map { b -> "Fusion ($a + $b)" } }

    private val devinModels = listOf(
        "Adaptive", "SWE-2.1", "SWE-2.1 Priority", "SWE-2", "SWE-2 Medium Priority", "SWE-2 Flash", "SWE-2 Flash Medium Priority", "Claude Fable 5.2", "Claude Opus 5.6",
        "Claude Opus 5.5", "GPT-6.3 Astra", "GPT-6.2 Astra", "GPT-6 Astra", "GPT-6 Sol", "GPT-6 Luna", "GPT-5.6 Sol", "GPT-5.6 Terra", "GPT-5.6 Luna", "GPT-6.2 Sol", "GPT-6.1 Sol", "GPT-6.1 Terra",
    ) + pairs + "DeepSeek V4 Pro"

    private fun speed(fast: String) = listOf(choice("speed", "Speed", "standard", "Standard", fast))

    val devin = of("devin", "SWE-2.1", ModelSettings.Offered(effort("high", "Low", "Medium", "High", "XHigh", "Max"), speed("Ultrafast")), devinModels) { if (it == "Adaptive") false else if (it == "SWE-2 Flash") null else true }
    val asking = devin.with("SWE-2 Flash", ModelSettings.Asking)
    val devinThreeLevels = devin.with("SWE-2 Flash", ModelSettings.Offered(effort("medium", "Medium", "High", "Max"), speed("Ultrafast")))
    val devinNothing = devin.with("Adaptive", ModelSettings.None)

    val claude = of(
        "claude",
        "Opus 5.6",
        ModelSettings.Offered(effort("high", "Default", "Low", "Medium", "High", "Xhigh", "Max"), listOf(AgentOption.Toggle("ultracode", "Ultracode", checked = false))),
        listOf("Default (recommended)", "Opus 5.6", "Fable 5.2", "Sonnet 5.6", "Haiku 5.5", "Opus 5.5", "Sonnet 5.5", "Fable 5.1", "Haiku 4.5", "Sonnet 5", "Opus 5", "Fable 5"),
        last = mapOf("Opus 5.6" to "High", "Haiku 5.5" to "Low"),
    ).copy(account = AccountUse("Work account", "5-hour limit, 71% used, resets 18:40", 0.71f))

    val codex = of(
        "codex",
        "GPT-6.3 Astra",
        ModelSettings.Offered(effort("medium", "Low", "Medium", "High", "Xhigh"), listOf(AgentOption.Toggle("fast", "Fast replies", checked = false))),
        listOf("GPT-6.3 Astra", "GPT-6.2 Astra", "GPT-6.2 Sol", "GPT-6.1 Terra", "GPT-6 Luna", "GPT-5.4 Mini"),
    ).copy(account = AccountUse("Work account", "5-hour limit, 12% used, resets 20:15", 0.12f))

    val cursor = of(
        "cursor",
        "Auto",
        ModelSettings.None,
        listOf("Auto", "grok-4.7", "grok-4.6", "composer-2.5", "claude-opus-5-6", "claude-opus-5-5", "claude-opus-5", "claude-opus-4-8", "gemini-4-neon", "gpt-6.2-sol", "gpt-6.1-sol"),
        hasSettings = { false },
    ).copy(agentSettings = AgentSettings(setsEffortItself = true))

    private val openCodeModels = listOf("Big Pickle", "DeepSeek V4.1 Flash", "Flint 1.1", "Hy4.1 Flash", "Iceman", "MiMo V2.6 Flash", "Muse Ember 1.1", "Nemotron 3.5 Lightning", "Nemotron 3.5 Super VL")
    val openCode = of("opencode", "Flint 1.1", ModelSettings.None, openCodeModels, last = mapOf("DeepSeek V4.1 Flash" to "Max")) { it !in listOf("Big Pickle", "Flint 1.1", "Iceman") }
    val openCodeSevenLevels = openCode.with("Muse Ember 1.1", ModelSettings.Offered(effort("default", "Minimal", "Low", "Medium", "High", "Xhigh", "Max", "Default")))

    val loading = openCode.copy(models = ModelListState.Loading(), settings = ModelSettings.Asking)
    val failed = openCode.copy(models = ModelListState.Failed("The models did not load", "The computer did not answer."), settings = ModelSettings.Unknown())
    val settingsFailed = openCode.copy(settings = ModelSettings.Unknown("The computer did not answer.", canRetry = true))
    val noChoice = openCode.copy(models = ModelListState.NoChoice, settings = ModelSettings.None)
    val untilStart = openCode.copy(models = ModelListState.UntilStart, settings = ModelSettings.Unknown())
    val notSetUp = untilStart.copy(agentId = "goose", agentName = "Goose")
    val armed = claude.copy(armedId = "codex")

    /** As much as a model can have: seven levels, a switch and a choice. */
    val everything = claude.copy(
        settings = ModelSettings.Offered(
            effort("high", "Default", "Minimal", "Low", "Medium", "High", "Xhigh", "Max"),
            listOf(AgentOption.Toggle("ultracode", "Ultracode", checked = false), choice("agent", "Agent", "default", "Default", "Reviewer", "Scout", "Planner")),
        ),
    )
    val onlyOthers = devin.with("SWE-2", ModelSettings.Offered(null, speed("Ultrafast")))

    /** 200 models, the picked one far down. */
    val twoHundred = devin.copy(models = ModelListState.Loaded(List(200) { ModelChoice("m$it", "Model $it", hasSettings = true) }, "m150"), label = "Model 150")

    /** Every agent, and everything an agent or a computer can say. */
    val all: Map<String, ModelPickerState> = mapOf(
        "devin" to devin,
        "asking" to asking,
        "three levels" to devinThreeLevels,
        "nothing to set" to devinNothing,
        "claude" to claude,
        "codex" to codex,
        "cursor" to cursor,
        "opencode" to openCode,
        "seven levels" to openCodeSevenLevels,
        "loading" to loading,
        "failed" to failed,
        "settings failed" to settingsFailed,
        "no choice" to noChoice,
        "until start" to untilStart,
        "two hundred" to twoHundred,
        "everything" to everything,
        "only others" to onlyOthers,
    )

    /** The page of the picked model. */
    fun ModelPickerState.page() = copy(path = listOf(ModelSheetRoute.Model))

    private fun ModelPickerState.with(model: String, settings: ModelSettings) =
        copy(label = model, models = (models as ModelListState.Loaded).copy(currentModelId = model), settings = settings)
}
