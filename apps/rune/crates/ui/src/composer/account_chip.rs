//! The Account a composer's agent runs, with its usage, as the model panel and the phone's model
//! sheet show it: a row that opens the list which picks another Account, follows the Project (or
//! the Default) again, or opens Manage accounts. The words come from
//! `model::settings::account_chip`.

use model::settings::accounts::UsageTone;
use rune::{El, el};
use theme::Tokens;

/// One reading of the account's usage: `5h 42%`.
#[derive(Clone, Debug, PartialEq)]
pub struct ChipReading {
    pub short: String,
    /// `5-hour`, `Weekly`, or a model's name.
    pub label: String,
    pub percent: i64,
    pub tone: UsageTone,
}

/// The status dot (`StatusDot`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipDot {
    Ok,
    Warning,
    Critical,
    SignedOut,
}

/// One menu row: the follow row (`id: None`) or an Account.
#[derive(Clone, Debug, PartialEq)]
pub struct AccountRow {
    pub id: Option<String>,
    pub title: String,
    pub detail: String,
    pub checked: bool,
    pub disabled: bool,
}

/// The account a composer runs and the ones it can pick.
#[derive(Clone, Debug, PartialEq)]
pub struct AccountChipView {
    /// `claude`, `codex` or `antigravity`: the act's target.
    pub provider: &'static str,
    pub name: String,
    /// The chat runs an Account of its own (the pin).
    pub chat_only: bool,
    pub readings: Vec<ChipReading>,
    pub dot: ChipDot,
    /// Why the account cannot run a turn ("Signed out"); none when it can.
    pub not_ready: Option<&'static str>,
    pub aria: String,
    pub switching: bool,
    pub open: bool,
    /// "Account for this chat" / "Account for this project".
    pub heading: String,
    pub rows: Vec<AccountRow>,
}

/// A press on the account's row or in its list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountAct {
    Open(bool),
    /// An Account, or `None` to follow the Project (or the Default) again.
    Choose(Option<String>),
    Manage,
}

/// The reading nearest its limit; the first one while all are as calm.
pub(super) fn main_reading(readings: &[ChipReading]) -> Option<&ChipReading> {
    let rank = |r: &ChipReading| match r.tone {
        UsageTone::Normal => 0,
        UsageTone::Warning => 1,
        UsageTone::Critical => 2,
    };
    readings.iter().rev().max_by_key(|r| rank(r))
}

pub(super) fn dot(t: &Tokens, d: ChipDot) -> El {
    let c = &t.colors;
    let fill = match d {
        ChipDot::Ok => c.success,
        ChipDot::Warning => c.warning,
        ChipDot::Critical => c.destructive,
        ChipDot::SignedOut => c.muted_foreground.alpha(0.5),
    };
    el().key("dot").w(6.0).h(6.0).radius(3.0).fill(fill).a11y_hidden()
}
