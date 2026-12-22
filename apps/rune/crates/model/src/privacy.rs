//! Telemetry consent (`lib/telemetry-api.ts`, `privacy-copy.ts` and `PrivacyParts.tsx`): the
//! host's `/api/telemetry` view, the changes a client sends, and the words every consent
//! surface shows. Consent belongs to the host, so nothing here is kept in a client setting.
//! `PRIVACY_COPY` mirrors React's table key for key (`parity-checklist.test.ts` checks).

use serde::{Deserialize, Serialize};

/// Settings → Privacy (`PRIVACY_PAGE_ID`).
pub const PAGE: &str = "privacy";
pub const ROUTE: &str = "/api/telemetry";
/// Where this device keeps that the user's last usage answer was No and the host has not
/// confirmed it, React's `localStorage` key (`UNSAVED_REFUSAL_KEY`), one per computer.
pub const UNSAVED_REFUSAL_KEY: &str = "troupe.telemetry.unsavedUsageRefusal";

pub const PRIVACY_COPY: &[(&str, &str)] = &[
    ("docs.url", "https://usetroupe.dev/docs/telemetry"),
    ("docs.link", "Read what we collect"),
    ("neverSent.label", "Never in the ping or usage stats"),
    ("neverSent.items", "Code|Prompts|File paths|Project names|Your name or email"),
    ("answers.usage.label", "Share usage stats"),
    ("answers.usage.description", "Which features, agents and models you use, how much, and the days you use it. Tied to a random install ID. If this computer is linked to Troupe Connect, one event ties that ID to a keyed hash of your account."),
    ("answers.errors.label", "Send error reports"),
    ("answers.errors.description", "Crashes, app errors, agent failures and failed saves or updates. A report carries the install ID, so it can be linked to your usage stats. It also carries an error message and a stack trace. Troupe replaces your home folder, paths, emails and tokens first, but text it does not recognise, such as a name, a key or part of a file, can still get through."),
    ("onboarding.title", "Help make Troupe better"),
    ("onboarding.body", "Choose what this computer shares with the Troupe team. You can change it any time in Settings, Privacy."),
    ("acquisition.label", "How did you hear about Troupe?"),
    ("acquisition.description", "Optional. Sent once with your usage stats."),
    ("acquisition.placeholder", "Choose one"),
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
    ("usage.description", "Which features, agents and models you use, how many turns and tokens, how long the app and your chats take to open, the days you use it, and where you heard about Troupe if you answer that question during setup. Tied to the install ID below. If this computer is linked to Troupe Connect, one event ties that ID to a keyed hash of your account."),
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

/// Where a new user heard about Troupe (`AcquisitionSource`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionSource {
    Github,
    X,
    Youtube,
    Friend,
    Search,
    Newsletter,
    Other,
}

/// `ACQUISITION_OPTIONS`. `None` declines to answer, and nothing is sent for it.
pub const ACQUISITION_OPTIONS: [(Option<AcquisitionSource>, &str); 8] = [
    (Some(AcquisitionSource::Github), "GitHub"),
    (Some(AcquisitionSource::X), "X or Twitter"),
    (Some(AcquisitionSource::Youtube), "YouTube"),
    (Some(AcquisitionSource::Friend), "A friend"),
    (Some(AcquisitionSource::Search), "Search"),
    (Some(AcquisitionSource::Newsletter), "A newsletter"),
    (Some(AcquisitionSource::Other), "Other"),
    (None, "Prefer not to say"),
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
    /// Consent changes the host has taken. Absent on an older host.
    #[serde(default)]
    pub consent_count: Option<u64>,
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
    /// The count of the view a grant acted on. An older host rejects this field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heard_from: Option<AcquisitionSource>,
}

/// The host's consent count as this client knows it. `elsewhere` grows when the count moved by
/// more than this client's own save (`changesElsewhere`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub count: Option<u64>,
    pub elsewhere: u64,
}

/// A consent answer the host keeps (`ConsentField`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Anonymous,
    Usage,
    Errors,
}

impl Field {
    pub const ALL: [Self; 3] = [Self::Anonymous, Self::Usage, Self::Errors];
}

impl Change {
    /// Whether this change refuses `field`; `None` leaves the field as it is.
    #[must_use]
    pub fn refuses(&self, field: Field) -> Option<bool> {
        match field {
            Field::Anonymous => self.anonymous.map(|on| !on),
            Field::Usage => self.usage.map(|c| c == Choice::Denied),
            Field::Errors => self.errors.map(|c| c == Choice::Denied),
        }
    }

    /// `fieldsStarted`: recording the notice alone starts usage sharing by default, so it counts
    /// as a grant.
    #[must_use]
    pub fn starts(&self, field: Field) -> bool {
        self.refuses(field) == Some(false) || (field == Field::Usage && self.noticed == Some(true) && self.usage.is_none())
    }

    /// Whether the host kept a refusal in `reply` although this change grants that field.
    #[must_use]
    pub fn ignored_in(&self, reply: &View) -> bool {
        Field::ALL.into_iter().any(|field| self.refuses(field) == Some(false) && reply.refuses(field))
    }

    /// `withCount`: a grant tells the host which count it acted on, so the host can ignore it
    /// after a newer refusal. This client's own saves in between do not make it older.
    #[must_use]
    pub fn with_count(self, acted_on: Known, now: Known) -> Self {
        if !Field::ALL.into_iter().any(|field| self.refuses(field) == Some(false)) {
            return self;
        }
        let known = if acted_on.elsewhere == now.elsewhere { now } else { acted_on };
        Self { consent_count: known.count, ..self }
    }

    /// A change that refuses `fields` and sets nothing else.
    #[must_use]
    pub fn refusing(fields: &[Field]) -> Self {
        let mut change = Self::default();
        for field in fields {
            match field {
                Field::Anonymous => change.anonymous = Some(false),
                Field::Usage => change.usage = Some(Choice::Denied),
                Field::Errors => change.errors = Some(Choice::Denied),
            }
        }
        change
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Word {
    at: u64,
    refused: bool,
}

/// The newest answer known for each field, from this client or read from the host
/// (`lastWords`). `at` numbers grow with each request asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LastWords([Word; 3]);

impl LastWords {
    fn hear(&mut self, at: u64, field: Field, refused: bool) {
        let word = &mut self.0[field as usize];
        if at >= word.at {
            *word = Word { at, refused };
        }
    }

    pub fn hear_change(&mut self, at: u64, change: &Change) {
        for field in Field::ALL {
            if let Some(refused) = change.refuses(field) {
                self.hear(at, field, refused);
            }
        }
    }

    /// A field that turned off since `before` was refused, maybe on another device.
    pub fn hear_view(&mut self, at: u64, before: Option<&View>, after: &View) {
        let Some(before) = before else { return };
        for field in Field::ALL {
            if !before.refuses(field) && after.refuses(field) {
                self.hear(at, field, true);
            }
        }
    }

    #[must_use]
    pub fn heard_after(&self, at: u64, field: Field) -> bool {
        self.0[field as usize].at > at
    }

    #[must_use]
    pub fn refused_after(&self, at: u64, field: Field) -> bool {
        self.0[field as usize].refused && self.heard_after(at, field)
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

    /// `refusedAnswers`: what may be saved without a user action, the notice and the refusals,
    /// never a grant.
    #[must_use]
    pub fn refusals(self) -> Change {
        let refused: Vec<Field> = Field::ALL.into_iter().filter(|field| self.change().refuses(*field) == Some(true)).collect();
        Change { noticed: Some(true), ..Change::refusing(&refused) }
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
    fn refuses(&self, field: Field) -> bool {
        match field {
            Field::Anonymous => !self.anonymous,
            Field::Usage => self.usage == Choice::Denied,
            Field::Errors => self.errors == Choice::Denied,
        }
    }

    /// Whether the host took a change that is not this client's `change` since `before`. The
    /// host counts each change that answers a field once.
    #[must_use]
    pub fn moved_elsewhere(&self, before: Option<&View>, change: Option<&Change>) -> bool {
        let own = change.is_some_and(|change| Field::ALL.into_iter().any(|field| change.refuses(field).is_some()));
        self.consent_count != before.and_then(|view| view.consent_count).map(|count| count + u64::from(own))
    }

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
