//! A routine that watches a web page or a price: what a client asks before it is
//! turned on, how it stands, and why a page cannot be watched. In `when` such a
//! routine is `{ kind: "page", url, tell, under?, currency?, beside?, every_ms,
//! active_hours? }`.

use std::borrow::Cow;
use std::fmt;

use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};

/// Why a page cannot be watched: the issue code of a refused `crew_page_try` or
/// save, the `stopReason` of a run that says so, and `problem` of a routine's
/// `page`.
///
/// `page_address_refused` (it is not https, has a name, password or key in it, or
/// leads into the network of the host's computer), `page_gone`, `page_refuses`
/// (the site does not want programs to look at it), `page_sign_in_needed`,
/// `page_needs_browser` (it has almost no text until its own programs run),
/// `page_unreadable` (too large, or a picture or a PDF file), `page_moved` (it
/// leads to another site; watch the page there), `page_no_price`,
/// `page_price_unclear` (it has several prices and none was picked, or another
/// one appeared at the place of the one that is watched),
/// `page_other_currency`, `page_already_under` (only when turning it on: the price
/// is under the limit now) and `page_no_answer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum CrewPageProblem {
    #[serde(rename = "page_address_refused")]
    AddressRefused,
    #[serde(rename = "page_gone")]
    Gone,
    #[serde(rename = "page_refuses")]
    Refuses,
    #[serde(rename = "page_sign_in_needed")]
    SignInNeeded,
    #[serde(rename = "page_needs_browser")]
    NeedsBrowser,
    #[serde(rename = "page_unreadable")]
    Unreadable,
    #[serde(rename = "page_moved")]
    Moved,
    #[serde(rename = "page_no_price")]
    NoPrice,
    #[serde(rename = "page_price_unclear")]
    PriceUnclear,
    #[serde(rename = "page_other_currency")]
    OtherCurrency,
    #[serde(rename = "page_already_under")]
    AlreadyUnder,
    #[serde(rename = "page_no_answer")]
    NoAnswer,
    #[serde(rename = "unknown", other)]
    Unknown,
}

/// An amount of money, in hundredths. On the wire it is a plain number:
/// `900000`, `12.5`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CrewAmount(u64);

/// 2^53 hundredths, up to where a number in JSON is exact.
const MOST: u64 = 1 << 53;

impl CrewAmount {
    /// `None` for more than a client can read exactly.
    #[must_use]
    pub fn of_hundredths(hundredths: u64) -> Option<Self> {
        (hundredths <= MOST).then_some(Self(hundredths))
    }

    #[must_use]
    pub fn hundredths(self) -> u64 {
        self.0
    }
}

impl Serialize for CrewAmount {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0.is_multiple_of(100) {
            serializer.serialize_u64(self.0 / 100)
        } else {
            serializer.serialize_f64(self.0 as f64 / 100.0)
        }
    }
}

impl<'de> Deserialize<'de> for CrewAmount {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let number = f64::deserialize(deserializer)?;
        let hundredths = (number * 100.0).round();
        let exact = hundredths / 100.0 == number;
        if !exact || !(0.0..=MOST as f64).contains(&hundredths) {
            return Err(D::Error::custom("not an amount of money"));
        }
        Ok(Self(hundredths as u64))
    }
}

impl JsonSchema for CrewAmount {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "CrewAmount".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "number", "minimum": 0 })
    }
}

/// A price on a page.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewPagePrice {
    pub amount: CrewAmount,
    /// ISO 4217, `IDR`.
    pub currency: String,
    /// For a person: `Rp 1.150.000`. In the words of the page, when it is from its
    /// text.
    pub shown: String,
    /// The amount as Troupe read `shown`, for a person: `$3,500` for "$3.500".
    /// Only there when `shown` can be read in another way too. Show both, so that
    /// a person sees a wrong reading before the page is watched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_as: Option<String>,
    /// The words that tell it from the other prices of the page, for a person to
    /// pick by. Send them back as `beside` of `when`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beside: Option<String>,
}

/// Payload of `crew_page_try`, a person's press: the host looks at the page now.
/// It saves nothing.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewPageTryPayload {
    /// The whole address, as it stands in `when`.
    pub url: String,
}

/// The reply to `crew_page_try`: what can be watched there.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewPageTried {
    /// Where the page was found, when it led to another address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found_at: Option<String>,
    /// Whether `tell: "changes"` works: it does not on a page that only has a
    /// price Troupe can read.
    pub changes: bool,
    /// The first lines of what Troupe reads there.
    pub preview: Vec<String>,
    /// One is the price; of several a person picks one. None: no price can be
    /// watched there.
    pub prices: Vec<CrewPagePrice>,
}

/// Payload of `crew_page_look`: look at the page of a routine now and not only
/// at its time. It answers `{ routine }` once that look is over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewPageLookPayload {
    pub routine_id: String,
}

/// Why a watch turned itself off: `reached`, its price fell under the limit and
/// the member was told, or `gave_up`, there was no good look for seven days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CrewPageOver {
    Reached,
    GaveUp,
    #[serde(other)]
    Unknown,
}

/// How a routine that watches a page stands: `page` of a routine. Turning it on
/// again begins anew. Times are epoch ms.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrewRoutinePage {
    /// Where the page is, when `url` of `when` led to another address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found_at: Option<String>,
    /// The last look that worked. Absent until the first one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looked_at: Option<u64>,
    /// When something last changed that counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_at: Option<u64>,
    /// The next look, which is not a run: `nextRunAt` is left out. Absent while
    /// the routine is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_look_at: Option<u64>,
    /// The price now, of a routine that watches one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<CrewPagePrice>,
    /// With the problem `page_price_unclear`: the prices that may be the one that
    /// is watched, `price` among them when it is still there. A person picks again,
    /// and any save of the routine then begins anew.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prices: Vec<CrewPagePrice>,
    /// How many lines are left out because they change all the time.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub leaves_out: u32,
    /// Something changed, and it is told later, because the member was told
    /// often enough today.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
    /// Why the page cannot be read, from when it is told until a look works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<CrewPageProblem>,
    /// Set when it turned itself off, with `overAt`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<CrewPageOver>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over_at: Option<u64>,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

/// Without the address and the price, which stay out of every log.
impl fmt::Debug for CrewRoutinePage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CrewRoutinePage")
            .field("looked_at", &self.looked_at)
            .field("problem", &self.problem)
            .field("over", &self.over)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_is_a_plain_number_and_never_a_rounded_one() {
        for (json, hundredths) in [("900000", 90_000_000), ("12.5", 1_250), ("0.07", 7)] {
            let amount: CrewAmount = serde_json::from_str(json).unwrap();
            assert_eq!(amount.hundredths(), hundredths);
            assert_eq!(serde_json::to_string(&amount).unwrap(), json);
        }
        for json in ["-1", "1.234", "1e300", "\"5\""] {
            assert!(serde_json::from_str::<CrewAmount>(json).is_err(), "{json}");
        }
        assert!(CrewAmount::of_hundredths(u64::MAX).is_none());
    }

    #[test]
    fn a_reason_this_build_does_not_know_is_read_as_unknown() {
        let read = |word: &str| serde_json::from_str::<CrewPageProblem>(word).unwrap();
        assert_eq!(read("\"page_gone\""), CrewPageProblem::Gone);
        assert_eq!(read("\"page_on_fire\""), CrewPageProblem::Unknown);
    }

    #[test]
    fn an_address_and_a_price_stay_out_of_a_debug_line() {
        let page = CrewRoutinePage {
            found_at: Some("https://toko.example/kopi".into()),
            price: Some(CrewPagePrice {
                amount: CrewAmount::of_hundredths(115_000_000).unwrap(),
                currency: "IDR".into(),
                shown: "Rp 1.150.000".into(),
                read_as: None,
                beside: None,
            }),
            ..Default::default()
        };
        let line = format!("{page:?}");
        assert!(!line.contains("toko") && !line.contains("1.150"), "{line}");
    }
}
