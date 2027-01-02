//! The Settings search indexes: App Preferences (`pages/app-preferences/search-index.ts`) and a
//! project's settings (`PROJECT_SETTINGS_SEARCH_INDEX` in `pages/project-settings/categories.tsx`).
//! Labels, descriptions and keywords are React's, in its order (`search_index_tests.rs` checks);
//! each anchor is the key of the row this client draws for that setting.

use super::search::{Entry, Runtime};

const fn e(page: &'static str, label: &'static str, description: &'static str, keywords: &'static [&'static str], anchor: Option<&'static str>) -> Entry {
    Entry {
        page,
        label,
        description,
        keywords,
        anchor,
        reveal: None,
        runtime: Runtime::Any,
    }
}

const fn on(entry: Entry, runtime: Runtime) -> Entry {
    Entry { runtime, ..entry }
}

/// The row sits in the closed disclosure `id`.
const fn inside(entry: Entry, id: &'static str) -> Entry {
    Entry { reveal: Some(id), ..entry }
}

pub const APP: [Entry; 83] = [
    // Remote access (#2840). Old Troupe Connect, tunnel and pairing search terms stay as
    // keywords, so they land on this page. Same Wi-Fi draws on desktop inside Advanced.
    e(
        "remote-access",
        "Remote access status",
        "Open this computer from your phone or another computer, and choose what those devices can do.",
        &["remote access", "remote", "status", "online", "set up", "phone", "troupe connect"],
        Some("remote-access-status"),
    ),
    e(
        "remote-access",
        "Troupe Connect account",
        "Troupe Connect uses your GitHub account to find your computers. Nothing else is shared.",
        &["troupe connect", "connect", "github", "sign in", "account", "plan", "cloud"],
        Some("remote-access-account"),
    ),
    e(
        "remote-access",
        "Computer name",
        "Shown on your other devices and in the computer picker.",
        &["name", "rename", "computer name", "host name", "hostname", "this computer"],
        Some("remote-access-name"),
    ),
    e(
        "remote-access",
        "Share this computer",
        "Let your signed-in devices open this computer.",
        &["share this computer", "reachable", "reachable through troupe connect", "troupe connect", "include this computer", "link computer", "remote access", "zero qr", "host", "relay"],
        Some("remote-access-reachable"),
    ),
    inside(
        e(
            "remote-access",
            "Let my devices make changes",
            "Prompt agents, run commands and edit files. When off, devices can only watch.",
            &["allow full control", "full control", "remote writes", "view only", "make changes", "let other devices make changes", "permissions"],
            Some("remote-access-device-writes"),
        ),
        "remote-access-advanced",
    ),
    e(
        "remote-access",
        "Devices",
        "Approve, remove, or change what each device can do.",
        &["devices", "paired devices", "approve", "reject", "revoke", "remove", "trust", "phone", "access"],
        Some("remote-access-devices"),
    ),
    e(
        "remote-access",
        "Ask before a new device joins",
        "You pick Full control or View only when you allow it. Signing in with your GitHub isn't enough on its own.",
        &["require approval for new devices", "approval", "device approval", "approve new devices", "new device", "join", "security", "trust"],
        Some("remote-access-device-approval"),
    ),
    e(
        "remote-access",
        "Add a device",
        "Sign in with GitHub on the device, or pair it with a code.",
        &["pair a device", "connect another device", "qr", "qrcode", "scan", "pair", "phone", "tablet", "mobile"],
        Some("remote-access-devices"),
    ),
    e(
        "remote-access",
        "Your computers",
        "Every computer on your Troupe Connect account.",
        &["computers", "fleet", "troupe connect", "disconnect", "server", "join"],
        Some("remote-access-computers"),
    ),
    inside(
        e(
            "remote-access",
            "End-to-end encrypted only",
            "Every connection goes through Troupe Connect's encrypted relay. Web addresses are turned off.",
            &["end-to-end encrypted relay only", "e2ee", "encrypted", "relay", "privacy", "security", "troupe connect"],
            Some("remote-access-e2ee-only"),
        ),
        "remote-access-advanced",
    ),
    inside(
        e(
            "remote-access",
            "Web address",
            "Quick address, Cloudflare named tunnel, your own HTTPS address, or the Troupe Connect address.",
            &["tunnel address", "tunnel", "cloudflare", "url", "stable", "hostname", "https"],
            Some("remote-access-web-address"),
        ),
        "remote-access-advanced",
    ),
    inside(
        on(
            e(
                "remote-access",
                "Same Wi-Fi",
                "Let devices on this network connect directly.",
                &["lan", "wifi", "wi-fi", "local network", "same network"],
                Some("remote-access-lan"),
            ),
            Runtime::Desktop,
        ),
        "remote-access-advanced",
    ),
    inside(
        e(
            "remote-access",
            "Troupe Connect server",
            "Use the hosted service, or your own Troupe Connect server.",
            &["self-host", "self hosted", "server url", "troupe connect server"],
            Some("remote-access-server-url"),
        ),
        "remote-access-advanced",
    ),
    inside(
        e(
            "remote-access",
            "Sign in with a GitHub token",
            "For your own server without a browser sign-in.",
            &["token", "pat", "personal access token", "github token"],
            Some("remote-access-token-sign-in"),
        ),
        "remote-access-advanced",
    ),
    inside(
        e(
            "remote-access",
            "Downloaded repositories folder",
            "Where Troupe downloads GitHub repositories that are not on this computer yet.",
            &["workspace", "folder", "clone", "repositories", "downloads"],
            Some("remote-access-workspace-folder"),
        ),
        "remote-access-advanced",
    ),
    // Privacy
    e(
        "privacy",
        "Anonymous daily ping",
        "Version, OS, processor type, release channel and app type, once a day, with a new random ID each time, so pings cannot be linked.",
        &["privacy", "telemetry", "ping", "anonymous", "analytics", "tracking"],
        Some("telemetry-anonymous"),
    ),
    e(
        "privacy",
        "Usage stats",
        "Which features, agents and models you use, how many turns and tokens, how long the app and your chats take to open, the days you use it, and where you heard about Troupe if you answer that question during setup. Tied to the install ID below. If this computer is linked to Troupe Connect, one event ties that ID to a keyed hash of your account.",
        &["privacy", "telemetry", "usage", "analytics", "statistics", "tracking", "opt out"],
        Some("telemetry-usage"),
    ),
    e(
        "privacy",
        "Error reports",
        "Crashes, app errors, agent failures and failed saves or updates. A report carries the install ID, so it can be linked to your usage stats. It also carries an error message and a stack trace. Troupe replaces your home folder, paths, emails and tokens first.",
        &["privacy", "telemetry", "crash", "error reports", "bug", "diagnostics"],
        Some("telemetry-errors"),
    ),
    e(
        "privacy",
        "Install ID",
        "A random ID made on this host. It is not your host ID.",
        &["privacy", "telemetry", "install id", "reset id", "identifier"],
        Some("telemetry-install-id"),
    ),
    // Troupe MCP
    e(
        "troupe-mcp",
        "Let other AI apps use Troupe",
        "Turn Troupe MCP on so Claude Code, Cursor or ChatGPT can start and watch chats.",
        &["troupe mcp", "mcp", "connector", "claude code", "cursor", "chatgpt", "codex", "external ai", "remote control"],
        Some("setting-troupe-mcp-enabled"),
    ),
    e(
        "troupe-mcp",
        "Let connected AI answer permission requests",
        "A connected AI can approve edits and commands for you.",
        &["troupe mcp", "approval", "permission", "approve", "external ai"],
        Some("setting-troupe-mcp-approvals"),
    ),
    e(
        "troupe-mcp",
        "Connected AI",
        "Which AI apps used Troupe MCP, and what they did.",
        &["troupe mcp", "connected", "clients", "activity", "who is connected"],
        Some("troupe-mcp-clients"),
    ),
    e(
        "troupe-mcp",
        "Connect your AI",
        "One prompt that connects any AI app to Troupe.",
        &["troupe mcp", "connect", "prompt", "setup", "helper", "url"],
        Some("troupe-mcp-connect"),
    ),
    // Preferences
    e("preferences", "Theme", "Pick the colors for the whole app.", &["theme", "color theme", "dark", "light", "appearance", "colors"], Some("color-theme")),
    e("preferences", "Interface zoom", "Make everything larger or smaller (50–300%).", &["ui zoom", "zoom", "interface scale", "window zoom", "magnify"], Some("ui-zoom-row")),
    on(
        e(
            "preferences",
            "Translucent sidebar",
            "Show the desktop through the project sidebar (macOS).",
            &["translucent", "transparent", "vibrancy", "glass", "blur", "sidebar", "appearance"],
            Some("translucent-rail"),
        ),
        Runtime::Macos,
    ),
    e("preferences", "Notify when a terminal agent finishes", "Notify when a long-running terminal tab goes quiet.", &["notification", "terminal", "idle", "agent"], Some("notify-terminal-idle")),
    e("preferences", "Notify when an agent chat turn finishes", "Notify when an agent chat turn ends and nothing is queued.", &["notification", "chat", "finished", "agent"], Some("notify-turn-finished")),
    e("preferences", "Notify when an agent chat needs you", "Notify when an agent waits for your approval or an answer.", &["notification", "approval", "permission", "question"], Some("notify-needs-you")),
    on(
        e(
            "preferences",
            "Push notifications on this device",
            "Receive Web Push alerts on this browser or installed PWA.",
            &["push", "notification", "web push", "phone", "locked", "background", "alerts"],
            None,
        ),
        Runtime::Web,
    ),
    on(
        e(
            "preferences",
            "Hide message content",
            "Show generic push alerts without chat titles or prompt text.",
            &["push", "privacy", "hide", "notification", "content"],
            None,
        ),
        Runtime::Any,
    ),
    on(
        e(
            "preferences",
            "Open links in",
            "Where links in chats, terminals, Markdown and files open.",
            &["url", "links", "browser", "open", "default browser"],
            Some("link-open-mode"),
        ),
        Runtime::Desktop,
    ),
    e("preferences", "Auto save", "Save editor files after you stop typing, and how soon.", &["editor", "autosave", "auto save", "save", "delay", "timeout"], Some("editor-auto-save")),
    // Rune's alone (#3010).
    e("preferences", "Show prompt suggestions", "Show the next prompt an agent predicts in the empty composer.", &["composer", "suggestion", "predict", "prediction", "next prompt", "ghost", "tab"], Some("prompt-suggestions")),
    e("preferences", "Steer with Enter", "Send a message into the running reply when the agent supports it.", &["composer", "steer", "steering", "enter", "queue", "send", "opencode"], Some("enter-steers")),
    e("preferences", "Default project color", "New projects start with this color.", &["theme", "appearance", "color", "new project"], Some("default-project-color")),
    // Terminal
    e("terminal", "Font size", "Terminal text size.", &["text size", "zoom"], Some("terminal-font-size-row")),
    e("terminal", "Default shell", "Set the default shell for new terminals.", &["bash", "zsh", "powershell", "fish"], Some("default-shell")),
    e("terminal", "Screen reader mode", "Make terminal output readable by screen readers.", &["accessibility", "a11y", "talkback", "voiceover", "nvda"], Some("terminal-screen-reader-mode")),
    // Rune draws one grid. WebGL and DOM do not change it, so the row is not offered.
    inside(on(e("terminal", "Renderer", "GPU-accelerated rendering for terminal output.", &["webgl", "dom", "gpu"], Some("terminal-renderer")), Runtime::Unported), "terminal-advanced"),
    inside(e("terminal", "Scrollback", "Number of lines to keep in terminal history.", &["history", "lines", "memory", "buffer"], Some("terminal-scrollback")), "terminal-advanced"),
    inside(
        e("terminal", "Automatic completion refresh", "Updates command suggestions while you type.", &["completion", "suggestions", "tab", "autocomplete"], Some("terminal-automatic-completion-refresh")),
        "terminal-advanced",
    ),
    e(
        "terminal-profiles",
        "Terminal profiles",
        "Save a shell with arguments, start folder and environment variables.",
        &["profile", "preset", "shell", "env", "environment", "cwd", "folder", "arguments"],
        None,
    ),
    // Agents
    e(
        "provider",
        "Accounts",
        "Add accounts, sign in, and choose the default account for each agent.",
        &["provider", "account", "claude", "codex", "antigravity", "login", "sign in", "subscription", "switch"],
        None,
    ),
    e("provider", "Usage and limits", "See how much of each limit every account has used.", &["usage", "limit", "rate limit", "quota", "reset"], None),
    e("ai-agents", "Available agents", "View ACP agent availability and warm/auth status.", &["acp", "agent", "coding assistant", "acp v2 (preview)"], Some("settings-available-agents")),
    e("ai-agents", "Close idle chats after", "How long a chat stays open after you leave it.", &["timeout", "session closed", "idle", "keep idle chats", "leave chat"], Some("agent-idle-window")),
    e("ai-agents", "Suggest automations from repeated chats", "Offer to schedule something you ask on several days.", &["automation", "schedule", "repeat", "suggestion", "recurring"], Some("suggest-automations")),
    inside(e("ai-agents", "If an answer goes quiet", "Cancel an answer that stops sending updates.", &["timeout", "idle", "silent", "turn"], Some("acpTurnIdleTimeoutSecs")), "agents-limits"),
    inside(e("ai-agents", "Longest one answer", "Stop an answer that is still writing.", &["timeout", "turn", "long answer"], Some("acpTurnTimeoutSecs")), "agents-limits"),
    inside(e("ai-agents", "Start a new chat", "How long to wait for an agent to start.", &["timeout", "new chat", "start"], Some("acpSessionNewTimeoutSecs")), "agents-limits"),
    inside(e("ai-agents", "Open a saved chat", "How long to wait to open a saved chat.", &["timeout", "resume", "reopen", "history"], Some("acpSessionReopenTimeoutSecs")), "agents-limits"),
    e(
        "subagents",
        "Let agents start other agents",
        "An agent chat can hand parts of a task to your other installed agents.",
        &["subagent", "sub-agent", "delegate", "orchestrator", "codex", "gemini", "child agent"],
        Some("subagent-enabled"),
    ),
    e("subagents", "Max running sub-agents", "Per chat. Extra starts are refused until one finishes.", &["subagent", "sub-agent", "limit", "parallel", "capacity"], Some("subagent-max-running")),
    e("subagents", "Max depth", "How many levels of sub-agents can start their own sub-agents.", &["subagent", "sub-agent", "depth", "nesting", "levels"], Some("subagent-max-depth")),
    e(
        "subagents",
        "Sub-agent profiles",
        "Each profile runs one agent with its own model, thinking level, mode and note.",
        &["subagent", "sub-agent", "profile", "model", "thinking", "effort", "mode", "note"],
        Some("subagent-profiles"),
    ),
    e(
        "subagents",
        "Sub-agent approvals",
        "Answer permission prompts in the chat, or let Troupe allow them.",
        &["subagent", "sub-agent", "approvals", "allow", "bypass", "permissions", "auto"],
        Some("subagent-profiles"),
    ),
    e("skills", "Skills", "See skills installed for every project and for the open project.", &["skill", "agents", "SKILL.md", "slash"], None),
    e(
        "mcp-servers",
        "MCP servers",
        "Manage global stdio, HTTP, and SSE servers, or browse the MCP catalog.",
        &["mcp", "model context protocol", "stdio", "http", "sse", "catalog", "registry", "browse", "discover", "marketplace", "connector"],
        None,
    ),
    e(
        "browser",
        "Shared agent profile",
        "Keep agent logins between chats, in every project.",
        &["browser", "profile", "cookies", "login", "sign in", "incognito", "logged out"],
        Some("browser-shared-profile"),
    ),
    e(
        "browser",
        "Ask before opening new sites",
        "Off: agents open public sites and devices on your local network without asking.",
        &["browser", "site", "website", "open", "navigate", "prompt", "ask", "allow", "local network", "lan", "device", "automation"],
        Some("browser-site-prompt"),
    ),
    e(
        "browser",
        "Ask before an agent submits a password",
        "Have agents ask you before they sign in to a site.",
        &["browser", "password", "sign in", "login", "prompt", "ask", "automation"],
        Some("browser-password-prompt"),
    ),
    e(
        "browser",
        "Show the agent effect",
        "The pixel pattern over a browser tab while an agent works in it.",
        &["browser", "effect", "pixel", "animation", "overlay", "agent", "automation"],
        Some("browser-agent-effect"),
    ),
    e("browser", "Clear agent profile", "Delete the shared agent profile logins and site data.", &["browser", "cookies", "sign out", "logins", "wipe", "reset"], Some("browser-clear")),
    e(
        "browser",
        "Pre-approved actions in every project",
        "Actions agents may take on the shared agent profile without asking.",
        &["browser", "upload", "download", "approve", "automation"],
        Some("browser-app-preapprovals"),
    ),
    e(
        "comu",
        "Enable Computer Use (Troupe Comu)",
        "Let agents inspect and operate native desktop apps on this machine.",
        &["comu", "computer use", "desktop", "native apps", "automation", "os permissions", "screen recording"],
        Some("settings-comu-enabled"),
    ),
    e(
        "comu",
        "Show virtual agent cursor",
        "Draw a click-through agent cursor badge while an agent drives desktop apps.",
        &["comu", "computer use", "cursor", "overlay", "badge", "pointer"],
        Some("settings-comu-cursor"),
    ),
    e(
        "comu",
        "Show screen-edge indicator",
        "Glow around the screen edges while an agent uses this computer.",
        &["comu", "computer use", "screen", "edge", "glow", "border", "remote", "indicator"],
        Some("settings-comu-screen-indicator"),
    ),
    e(
        "comu",
        "Allowed apps in every project",
        "Desktop apps agents may operate across all projects without asking.",
        &["comu", "computer use", "allowed apps", "allowlist", "bundle id"],
        Some("comu-app-allowed-apps"),
    ),
    // App
    e("shortcuts", "Keyboard shortcuts", "Customize keyboard shortcuts to match your workflow.", &["hotkeys", "bindings", "keybindings"], None),
    e(
        "experimental",
        "Experimental",
        "Early clients and features to try on this device, such as the Rune client.",
        &["rune", "experimental", "beta", "preview", "new client", "classic"],
        None,
    ),
    // Rune's alone (#4118): React has no Glass.
    e("experimental", "Glass", "Frosted window, menus and dialogs, over any dark theme.", &["translucent", "transparent", "vibrancy", "glass", "blur", "frosted", "appearance"], Some("glass")),
    e("experimental", "Glass opacity", "How much of the desktop the window covers.", &["translucent", "transparent", "transparency", "opacity", "glass", "blur", "appearance"], Some("glass-opacity")),
    // Rune's alone too (#4221): React has only the slash menu.
    e("experimental", "Call skills with $", "Type $ for skills. The / menu lists commands first.", &["skill", "dollar", "slash", "command", "composer", "trigger"], Some("skills-by-dollar")),
    on(
        e("about", "Check for updates", "Your Troupe version, and a check for a newer one.", &["version", "upgrade", "update", "about"], Some("check-updates")),
        Runtime::Desktop,
    ),
    on(
        e("about", "Release channel", "Choose the Stable or Nightly update track.", &["nightly", "stable", "prerelease", "beta", "channel"], Some("release-channel-row")),
        Runtime::Desktop,
    ),
    on(
        e(
            "about",
            "Check for updates automatically",
            "Automatically check for updates.",
            &["automatic", "version", "auto-update"],
            Some("auto-update"),
        ),
        Runtime::Desktop,
    ),
    on(
        e(
            "about",
            "Server",
            "Address, port and update channel for this Troupe server.",
            &["server", "address", "port", "host", "bind", "remote", "restart"],
            Some("server"),
        ),
        Runtime::Web,
    ),
    on(
        e(
            "about",
            "Who can connect",
            "Devices and access are in Remote access.",
            &["remote writes", "let other devices make changes", "devices", "access"],
            Some("server-who-can-connect"),
        ),
        Runtime::Web,
    ),
    on(
        e("about", "Server version", "The web client updates together with the termul-server.", &["version", "upgrade", "server"], Some("server-version")),
        Runtime::Web,
    ),
    e("about", "Report a bug", "File an issue with a redacted diagnostics bundle.", &["bug", "issue", "report", "feedback"], Some("report-bug")),
    e("about", "Logs", "Export or copy application logs to troubleshoot issues.", &["logs", "export", "troubleshoot", "debug", "diagnostics"], Some("application-log")),
    e("about", "Reset all settings", "Restore all settings to their default values.", &["restore", "defaults", "clear"], Some("reset-settings")),
];

pub const PROJECT: [Entry; 12] = [
    e(
        "provider",
        "Claude account",
        "Choose the Claude account that chats in this project use.",
        &["provider", "account", "claude", "work", "personal", "switch"],
        None,
    ),
    e(
        "browser",
        "Browse logged out in this project",
        "Agents start logged out and keep nothing after the chat ends.",
        &["ephemeral", "incognito", "private", "profile", "cookies", "login", "browser"],
        Some("browser-project-ephemeral"),
    ),
    e(
        "browser",
        "Allowed sites",
        "Sites agents open in this project without asking.",
        &["browser", "allow list", "allowlist", "origin", "domain", "website", "automation"],
        Some("browser-project-allow-list"),
    ),
    e(
        "browser",
        "Pre-approved actions",
        "Actions agents may take on a site in this project without asking.",
        &["browser", "password", "payment", "upload", "download", "approve"],
        Some("browser-project-preapprovals"),
    ),
    e(
        "comu",
        "Allowed apps in this project",
        "Desktop apps agents operate in this project without asking.",
        &["comu", "computer use", "allowed apps", "allowlist", "desktop", "native"],
        Some("comu-project-allowed-apps"),
    ),
    e("general", "Project name", "Basic project identification.", &["rename", "title"], Some("project-name-row")),
    e("general", "Root directory", "Project location on disk.", &["path", "folder", "location"], Some("project-root-row")),
    e("general", "Project color", "Project color and appearance.", &["theme", "color", "appearance"], Some("project-color-row")),
    e("general", "Project icon", "Upload a custom icon or reset to the default.", &["icon", "logo", "image", "avatar", "upload"], Some("project-icon-row")),
    e("env-vars", "Environment variables", "Secrets and config injected into your shell session.", &["env", "secrets", "config", "dotenv"], None),
    e("shell", "Default shell", "The shell new terminals in this project open with.", &["bash", "zsh", "powershell", "terminal"], Some("project-default-shell-row")),
    e("symlinks", "Worktree symlinks", "Directories to symlink from the project root into worktrees.", &["node_modules", "gitignore", "shared dependencies"], None),
];

/// `appPrefSearchIndex()`: the entries whose rows this runtime draws. The web client has no
/// updater; the desktop app has no server form; the translucent sidebar is macOS only; the
/// terminal renderer row is not drawn.
pub fn app(web: bool) -> Vec<&'static Entry> {
    listed(web, cfg!(target_os = "macos"))
}

/// [`app`] with the macOS check supplied, so a test can cover both desktops.
pub fn listed(web: bool, macos: bool) -> Vec<&'static Entry> {
    APP.iter()
        .filter(|entry| match entry.runtime {
            Runtime::Any => true,
            Runtime::Desktop => !web,
            Runtime::Web => web,
            Runtime::Macos => !web && macos,
            Runtime::Unported => false,
        })
        .collect()
}

pub fn project() -> Vec<&'static Entry> {
    PROJECT.iter().collect()
}

#[cfg(test)]
#[path = "search_index_tests.rs"]
mod tests;
