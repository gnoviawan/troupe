//! One look at a page: fetched, and read into lines and prices.

use troupe_protocol::ws::{CrewPageProblem, CrewPageTried};
use url::Url;

use super::fetch::{Ask, Fetched, Got, Mark, Refusal};
use super::price::Prices;
use super::{address, html, price, Fetcher, PageState, PageWatch};

/// Lines of a page that a person sees before it is watched.
const PREVIEW_LINES: usize = 6;
const PREVIEW_CHARS: usize = 160;
/// A page with a field for a password and less than this to read is the way in
/// and not the page.
const LITTLE_BESIDE_PASSWORD: usize = 400;

/// What a look brought.
pub(in crate::automation) enum Looked {
    /// The site says that it is as at the last look.
    Same,
    Read(Box<Reading>),
}

#[derive(Clone)]
pub(in crate::automation) struct Reading {
    pub(super) url: Url,
    pub(super) mark: Option<Mark>,
    pub(super) lines: Vec<String>,
    pub(super) prices: Prices,
}

impl Fetcher {
    /// Looks at the page of `watch`, of which `state` is known. An address that
    /// leads to another site is refused, also at the first look: whoever turns
    /// it on has not seen that one.
    pub(in crate::automation) async fn look(
        &self,
        watch: &PageWatch,
        state: &PageState,
        now_ms: i64,
    ) -> Result<Looked, Refusal> {
        let url = address::read(state.found_at().unwrap_or(&watch.url))?;
        let site = address::site_of(&url);
        let ask = Ask {
            url: &url,
            within: Some(&site),
            mark: state.mark(),
        };
        match self.fetch(&ask, now_ms).await? {
            Got::Same => Ok(Looked::Same),
            Got::Page(page) => Ok(Looked::Read(Box::new(read(page).await?))),
        }
    }

    /// Looks at `address` for a person who is choosing what to watch.
    pub(in crate::automation) async fn try_out(
        &self,
        address: &str,
        now_ms: i64,
    ) -> Result<CrewPageTried, Refusal> {
        let url = address::read(address)?;
        let ask = Ask {
            url: &url,
            within: None,
            mark: None,
        };
        let page = match self.fetch(&ask, now_ms).await? {
            Got::Same => return Err(CrewPageProblem::NoAnswer.into()),
            Got::Page(page) => read(page).await?,
        };
        let cut = |line: &String| line.chars().take(PREVIEW_CHARS).collect();
        Ok(CrewPageTried {
            changes: page.has_words(),
            preview: page.lines.iter().take(PREVIEW_LINES).map(cut).collect(),
            found_at: (page.url != url).then(|| page.url.to_string()),
            prices: page.prices.list,
        })
    }
}

impl Reading {
    /// Whether there is enough to read that a change of it means something.
    pub(super) fn has_words(&self) -> bool {
        html::letters(&self.lines) >= html::LITTLE
    }
}

/// Reads `page` on another thread: a large one takes a moment.
async fn read(page: Fetched) -> Result<Reading, Refusal> {
    tokio::task::spawn_blocking(move || read_page(page))
        .await
        .unwrap_or(Err(CrewPageProblem::Unreadable.into()))
}

pub(super) fn read_page(page: Fetched) -> Result<Reading, Refusal> {
    let Fetched { url, html, mark } = page;
    let page = html::parse(&html).ok_or(CrewPageProblem::Unreadable)?;
    let lines = html::lines(&page);
    let letters = html::letters(&lines);
    if letters < LITTLE_BESIDE_PASSWORD && html::asks_password(&page) {
        return Err(CrewPageProblem::SignInNeeded.into());
    }
    let prices = price::prices(&page, &lines);
    if letters < html::LITTLE && prices.list.is_empty() {
        return Err(CrewPageProblem::NeedsBrowser.into());
    }
    Ok(Reading {
        url,
        mark,
        lines,
        prices,
    })
}
