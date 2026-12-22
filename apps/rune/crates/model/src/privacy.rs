//! Telemetry consent (`lib/telemetry-api.ts`, `privacy-copy.ts` and `PrivacyParts.tsx`): the
//! host's `/api/telemetry` view, the changes a client sends, and the words every consent
//! surface shows. Consent belongs to the host, so nothing here is kept in a client setting.
//! `PRIVACY_COPY` mirrors React's table key for key (`parity-checklist.test.ts` checks).

use serde::{Deserialize, Serialize};

/// Settings → Privacy (`PRIVACY_PAGE_ID`).
pub const PAGE: &str = "privacy";
pub const ROUTE: &str = "/api/telemetry";

pub const PRIVACY_COPY: &[(&str, &str)] = &[
    ("docs.url", "https://usetroupe.dev/docs/telemetry"),
    ("docs.link", "Read what we collect"),
    ("neverSent.label", "Never in the ping or usage stats"),
    ("neverSent.items", "Code|Prompts|File paths|Project names|Your name or email"),
    ("answers.usage.label", "Share usage stats"),
    ("answers.usage.description", "Which features and agents you use, and the days you use it. Tied to a random install ID. If this computer is linked to Troupe Connect, one event ties that ID to a keyed hash of your account."),
    ("answers.errors.label", "Send error reports"),
    ("answers.errors.description", "Crashes, app errors, agent failures and failed saves or updates. A report carries the install ID, so it can be linked to your usage stats. It also carries an error message and a stack trace. Troupe replaces your home folder, paths, emails and tokens first, but text it does not recognise, such as a name, a key or part of a file, can still get through."),
    ("onboarding.title", "Help make Troupe better"),
    ("onboarding.body", "Choose what this computer shares with the Troupe team. You can change it any time in Settings, Privacy."),
    ("onboarding.ping", "Troupe also sends an anonymous ping."),
    ("notice.title", "Troupe now shares usage stats"),
    ("notice.body", "Which features and agents you use, tied to a random install ID. Never your code, prompts or file paths."),
    ("notice.settings", "Privacy settings"),
    ("notice.gotIt", "Got it"),
    ("page.title", "Privacy"),
    ("page.description", "What this host sends to the Troupe team. The anonymous ping and usage stats never contain your code, prompts, file paths or project names."),
    ("sharing.title", "Sharing"),
    ("sharing.description", "Applies to this host and every device paired with it."),
    ("anonymous.label", "Anonymous daily ping"),
    ("anonymous.description", "Version, OS, processor type, release channel and app type, once a day, with a new random ID each time, so pings cannot be linked."),
    ("usage.label", "Usage stats"),
    ("usage.description", "Which features and agents you use, how long the app takes to start, and the days you use it. Tied to the install ID below. If this computer is linked to Troupe Connect, one event ties that ID to a keyed hash of your account."),
    ("errors.label", "Error reports"),
    ("errors.description", "Crashes, app errors, agent failures and failed saves or updates. A report carries the install ID, so it can be linked to your usage stats. It also carries an error message and a stack trace. Troupe replaces your home folder, paths, emails and tokens first, but text it does not recognise, such as a name, a key or part of a file, can still get through."),
    ("install.title", "This install"),
    ("install.description", "A random ID made on this host. It is not your host ID."),
    ("install.label", "Install ID"),
    ("install.reset", "Reset ID"),
    ("footnote.before", "Set"),
    ("footnote.or", "or"),
    ("footnote.after", "to turn everything off on this host."),
    ("off.word", "Off"),
    ("off.before", "Nothing is sent."),
    ("off.env", "is set where this host runs. Remove it to use the switches below."),
    ("off.ci", "is set, so this host counts as a CI run. Telemetry stays off in CI."),
    ("off.config", "is false in server-config.json. Remove it to use the switches below."),
    ("wizard.title", "Privacy"),
    ("wizard.body", "The anonymous ping and usage stats never contain your code, prompts, file paths or project names. Anonymous daily ping. Version, OS, processor type, release channel and app type, once a day, with a new random ID each time, so pings cannot be linked. DO_NOT_TRACK=1, TROUPE_TELEMETRY=off or a CI run turns everything off."),
    ("error.load", "Could not read the privacy settings of this host."),
    ("error.save", "Could not save the change. Try again."),
    ("error.continueUnsaved", "Continue without saving"),
    ("viewOnly", "View only on this device. The host owner changes what this host shares."),
];

/// The string for `key`. Panics on an unknown key: a typo is a bug, caught by any test that
/// draws the row.
#[must_use]
pub fn copy(key: &str) -> &'static str {
    PRIVACY_COPY
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
        .unwrap_or_else(|| panic!("privacy copy has no key {key}"))
}

pub fn never_sent() -> impl Iterator<Item = &'static str> {
    copy("neverSent.items").split('|')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Undecided,
    Granted,
    Denied,
}

impl Choice {
    #[must_use]
    pub fn answered(yes: bool) -> Self {
        if yes { Self::Granted } else { Self::Denied }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisabledBy {
    Env,
    Ci,
    Config,
}

/// What the host answers on [`ROUTE`] (`TelemetryView`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct View {
    pub install_id: String,
    pub anonymous: bool,
    pub usage: Choice,
    pub errors: Choice,
    pub noticed_at_ms: Option<i64>,
    pub disabled_by: Option<DisabledBy>,
    pub disabled_by_var: Option<String>,
}

/// A `PUT` body (`TelemetryConsentChange`): the host leaves an absent field as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Change {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anonymous: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Choice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errors: Option<Choice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub noticed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset_install_id: Option<bool>,
}

impl Change {
    /// These answers with `later`'s on top. An ID reset happens once, so it is not carried.
    #[must_use]
    pub fn then(self, later: Self) -> Self {
        Self {
            anonymous: later.anonymous.or(self.anonymous),
            usage: later.usage.or(self.usage),
            errors: later.errors.or(self.errors),
            noticed: later.noticed.or(self.noticed),
            reset_install_id: None,
        }
    }

    /// `view` has every answer given here.
    #[must_use]
    pub fn holds_in(&self, view: &View) -> bool {
        self.anonymous.is_none_or(|v| v == view.anonymous)
            && self.usage.is_none_or(|v| v == view.usage)
            && self.errors.is_none_or(|v| v == view.errors)
    }
}

/// The two onboarding answers (`PrivacyAnswers`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answers {
    pub usage: bool,
    pub errors: bool,
}

impl Answers {
    /// `DEFAULT_PRIVACY_ANSWERS`.
    pub const DEFAULT: Self = Self { usage: true, errors: false };
    pub const ALL_OFF: Self = Self { usage: false, errors: false };

    /// `answersChange`: both answers and the notice.
    #[must_use]
    pub fn change(self) -> Change {
        Change {
            noticed: Some(true),
            usage: Some(Choice::answered(self.usage)),
            errors: Some(Choice::answered(self.errors)),
            ..Change::default()
        }
    }

    /// `setupPrivacyBody`: the `privacy` field of `/setup/apply`.
    #[must_use]
    pub fn setup_body(self) -> serde_json::Value {
        serde_json::json!({ "usageStats": self.usage, "errorReports": self.errors })
    }
}

impl Default for Answers {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Why telemetry is off whatever the choices say (`offReason`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OffReason {
    pub code: String,
    pub text: &'static str,
}

impl View {
    /// `recordedAnswers`.
    #[must_use]
    pub fn answers(&self) -> Answers {
        Answers {
            usage: self.usage != Choice::Denied,
            errors: self.errors == Choice::Granted,
        }
    }

    #[must_use]
    pub fn needs_notice(&self) -> bool {
        self.noticed_at_ms.is_none() && self.disabled_by.is_none()
    }

    #[must_use]
    pub fn usage_on(&self) -> bool {
        self.noticed_at_ms.is_some() && self.answers().usage
    }

    #[must_use]
    pub fn off_reason(&self) -> Option<OffReason> {
        let variable = |fallback: &str| self.disabled_by_var.clone().unwrap_or_else(|| fallback.to_owned());
        Some(match self.disabled_by? {
            DisabledBy::Env => {
                let variable = variable("DO_NOT_TRACK");
                let code = if variable == "TROUPE_TELEMETRY" { "TROUPE_TELEMETRY=off".to_owned() } else { variable };
                OffReason { code, text: copy("off.env") }
            }
            DisabledBy::Ci => OffReason { code: variable("CI"), text: copy("off.ci") },
            DisabledBy::Config => OffReason { code: "telemetry.enabled".to_owned(), text: copy("off.config") },
        })
    }
}

/// How the user left an onboarding step forward (`TelemetryStepOutcome`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepOutcome {
    Completed,
    Skipped,
}

impl StepOutcome {
    #[must_use]
    pub fn picked(picked: bool) -> Self {
        if picked { Self::Completed } else { Self::Skipped }
    }
}

#[cfg(test)]
#[path = "privacy_tests.rs"]
mod tests;
