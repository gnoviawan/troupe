//! Agent logos and colours (`AgentGlyph`, `AgentIcon`, `agent-icon-catalog.ts`).
//!
//! Resolution is the web client's chain: a persisted custom icon, then the
//! Troupe registry overlay's icon/name/brand colour, then the bundled ACP
//! registry SVG, then the first character of the display name (or `?`). SVGs
//! are sanitized before they reach `ImageCache`, whose decoder applies Rune's
//! XML, nesting, reference and pixel budgets on desktop and wasm.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rune::{Color, El, Image, ImageCache, SurfaceFit, el, row, text};
use serde_json::Value;
use theme::Tokens;

use crate::type_::sans;

mod data;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

/// More SVG than a logo can need; the decoder's byte and pixel caps still apply.
pub const MAX_ICON_BYTES: usize = 256 * 1024;

/// The memo tables are content-keyed, so entries stay correct across overlay
/// swaps and agent renames. The caps bound them; a full table starts over
/// rather than growing without end, and reparsing a dropped entry is cheap.
const VALID_MEMO_CAP: usize = 128;
const PREPARED_MEMO_CAP: usize = 128;
const PREPARED_VARIANTS_CAP: usize = 8;

#[cfg(test)]
thread_local! {
    static SVG_PARSES: std::cell::Cell<usize> = std::cell::Cell::new(0);
}

fn counted_parse(xml: &str) -> Result<roxmltree::Document<'_>, roxmltree::Error> {
    #[cfg(test)]
    SVG_PARSES.with(|count| count.set(count.get() + 1));
    roxmltree::Document::parse(xml)
}

/// One overlay override (`AcpAgentOverride`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentOverride {
    pub id: String,
    pub name: Option<String>,
    pub hidden: bool,
    pub icon: Option<String>,
    pub brand_color: Option<AgentBrandColor>,
}

/// The light/dark brand colours of a single-colour (`currentColor`) logo.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentBrandColor {
    pub light: String,
    pub dark: String,
    pub gradient: Option<AgentBrandGradient>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentBrandGradient {
    pub light: [String; 2],
    pub dark: [String; 2],
}

/// One catalog row (`BundledIconEntry`). Overlay rows precede bundled rows.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogEntry {
    pub id: String,
    pub key: String,
    pub label: String,
    pub svg: String,
    pub brand_color: Option<AgentBrandColor>,
}

/// The ACP catalog after Troupe's overlay has replaced or added rows.
#[derive(Clone, Debug, Default)]
pub struct AgentIconCatalog {
    entries: Vec<CatalogEntry>,
    by_key: HashMap<String, usize>,
    by_svg: HashMap<String, usize>,
}

impl AgentIconCatalog {
    pub fn new(overrides: &[AgentOverride]) -> Self {
        let mut catalog = AgentIconCatalog::default();
        for (id, label, svg) in data::BUNDLED {
            let own = overrides.iter().find(|own| own.id == *id);
            let icon_svg = own.and_then(|own| own.icon.clone()).unwrap_or_else(|| (*svg).to_owned());
            let branded = is_single_colour(&icon_svg);
            let entry = CatalogEntry {
                id: (*id).to_owned(),
                key: format!("acp:{id}"),
                label: own.and_then(|own| own.name.clone()).unwrap_or_else(|| (*label).to_owned()),
                svg: icon_svg,
                brand_color: own.and_then(|own| own.brand_color.clone()).filter(|_| branded),
            };
            catalog.insert(entry, Some((*svg).to_owned()));
        }
        let bundled: HashSet<&str> = data::BUNDLED.iter().map(|(id, _, _)| *id).collect();
        for own in overrides {
            if bundled.contains(own.id.as_str()) {
                continue;
            }
            let Some(icon) = own.icon.clone() else {
                continue;
            };
            let branded = is_single_colour(&icon);
            catalog.insert(
                CatalogEntry {
                    id: own.id.clone(),
                    key: format!("acp:{}", own.id),
                    label: own.name.clone().unwrap_or_else(|| own.id.clone()),
                    svg: icon,
                    brand_color: own.brand_color.clone().filter(|_| branded),
                },
                None,
            );
        }
        catalog
    }

    fn insert(&mut self, entry: CatalogEntry, bundled_svg: Option<String>) {
        let at = self.entries.len();
        self.by_key.insert(entry.key.clone(), at);
        self.by_svg.insert(entry.svg.clone(), at);
        if let Some(svg) = bundled_svg {
            self.by_svg.entry(svg).or_insert(at);
        }
        self.entries.push(entry);
    }

    /// `catalog.byKey("acp:<templateId>")`.
    pub fn by_key(&self, key: &str) -> Option<&CatalogEntry> {
        self.by_key.get(key).map(|at| &self.entries[*at])
    }

    /// `catalog.bySvg(svg)`, including a bundled logo the overlay replaced.
    pub fn by_svg(&self, svg: &str) -> Option<&CatalogEntry> {
        self.by_svg.get(svg).map(|at| &self.entries[*at])
    }

    /// `catalog.brandColor(icon, templateId)`: only catalog SVGs are branded.
    pub fn brand_color(&self, icon: Option<&str>, template_id: Option<&str>) -> Option<&AgentBrandColor> {
        if let Some(icon) = icon {
            return self.by_svg(icon).and_then(|entry| entry.brand_color.as_ref());
        }
        template_id
            .and_then(|id| self.by_key(&format!("acp:{id}")))
            .and_then(|entry| entry.brand_color.as_ref())
    }

    pub fn entries(&self) -> &[CatalogEntry] {
        &self.entries
    }
}

/// Parses the `overrides` of Troupe's overlay document or host reply.
pub fn overlay_overrides(value: &Value) -> Vec<AgentOverride> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let Some(overrides) = value.get("overrides").and_then(Value::as_array) else {
        return out;
    };
    for own in overrides {
        let Some(id) = own.get("id").and_then(Value::as_str).map(str::trim).filter(|id| !id.is_empty()) else {
            continue;
        };
        if !seen.insert(id.to_owned()) {
            continue;
        }
        out.push(AgentOverride {
            id: id.to_owned(),
            name: own.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned),
            hidden: own.get("hidden").and_then(Value::as_bool).unwrap_or(false),
            icon: own.get("icon").and_then(Value::as_str).filter(|s| !s.is_empty()).and_then(sanitize_svg),
            brand_color: own.get("brandColor").and_then(brand_color),
        });
    }
    out
}

fn brand_color(value: &Value) -> Option<AgentBrandColor> {
    let light = value.get("light")?.as_str()?;
    let dark = value.get("dark")?.as_str()?;
    if !hex6(light) || !hex6(dark) {
        return None;
    }
    let gradient = value.get("gradient").and_then(|gradient| {
        Some(AgentBrandGradient {
            light: stops(gradient.get("light"))?,
            dark: stops(gradient.get("dark"))?,
        })
    });
    Some(AgentBrandColor { light: light.to_owned(), dark: dark.to_owned(), gradient })
}

fn hex6(value: &str) -> bool {
    value.strip_prefix('#').is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn stops(value: Option<&Value>) -> Option<[String; 2]> {
    match value?.as_array()?.as_slice() {
        [from, to] => {
            let (from, to) = (from.as_str()?, to.as_str()?);
            (hex6(from) && hex6(to)).then(|| [from.to_owned(), to.to_owned()])
        }
        _ => None,
    }
}

/// The overlay seed bundled with the client, used until the host's copy lands.
pub fn bundled_overrides() -> Vec<AgentOverride> {
    serde_json::from_str::<Value>(data::TROUPE_OVERLAY)
        .ok()
        .map(|value| overlay_overrides(&value))
        .unwrap_or_default()
}


/// Owned agent identity for a view specification (`AgentChoice`, a rail row or
/// a picker row). `input` borrows it only while the element is built.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentIconData {
    pub agent_id: Option<String>,
    pub template_id: Option<String>,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub definition_icon: Option<String>,
}

impl AgentIconData {
    pub fn input(&self) -> AgentIconInput<'_> {
        AgentIconInput {
            agent_id: self.agent_id.as_deref(),
            template_id: self.template_id.as_deref(),
            name: self.name.as_deref(),
            icon: self.icon.as_deref(),
            definition_icon: self.definition_icon.as_deref(),
        }
    }
}

/// What the caller knows about one agent. `icon` is the persisted custom icon;
/// `definition_icon` is an agent definition's own icon (`AgentIcon`'s `def.icon`).
#[derive(Clone, Copy, Debug, Default)]
pub struct AgentIconInput<'a> {
    pub agent_id: Option<&'a str>,
    pub template_id: Option<&'a str>,
    pub name: Option<&'a str>,
    pub icon: Option<&'a str>,
    pub definition_icon: Option<&'a str>,
}

/// The resolved name, SVG and brand. The SVG is still in its stored form;
/// `prepare_svg` normalizes and sanitizes it for rasterization.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedAgentIcon {
    pub display_name: String,
    pub svg: Option<String>,
    pub brand_color: Option<AgentBrandColor>,
    pub template_id: Option<String>,
}

/// The web client's resolution precedence.
pub fn resolve(catalog: &AgentIconCatalog, input: AgentIconInput<'_>) -> ResolvedAgentIcon {
    resolve_validating(catalog, input, |icon| sanitize_svg(icon).is_some())
}

/// `resolve` with the icon validity check the caller chooses. `AgentIcons`
/// passes its content-keyed memo so a repeat frame never reparses a custom icon.
pub(crate) fn resolve_validating(catalog: &AgentIconCatalog, input: AgentIconInput<'_>, valid: impl Fn(&str) -> bool) -> ResolvedAgentIcon {
    let template_id = input
        .template_id
        .or_else(|| input.agent_id.filter(|id| id.starts_with(model::selector::aliases::REGISTRY_PREFIX) || model::selector::aliases::is_legacy_agent_id(id)))
        .map(model::selector::aliases::canonical_agent_id)
        .map(str::to_owned)
        .or_else(|| {
            input
                .agent_id
                .filter(|id| catalog.by_key(&format!("acp:{id}")).is_some())
                .map(str::to_owned)
        });
    let entry = template_id.as_deref().and_then(|id| catalog.by_key(&format!("acp:{id}")));
    let stored_icon = |icon: Option<&str>| icon.filter(|icon| !icon.is_empty() && valid(icon)).map(str::to_owned);
    let svg = stored_icon(input.icon)
        .or_else(|| stored_icon(input.definition_icon))
        .or_else(|| entry.map(|entry| entry.svg.clone()));
    let display_name = input
        .name
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .or_else(|| entry.map(|entry| entry.label.clone()))
        .or_else(|| input.agent_id.map(str::to_owned))
        .unwrap_or_default();
    let brand_color = catalog
        .brand_color(input.icon.or(input.definition_icon), template_id.as_deref())
        .cloned()
        .filter(|_| svg.as_deref().is_some_and(is_single_colour));
    ResolvedAgentIcon { display_name, svg, brand_color, template_id }
}

fn is_single_colour(svg: &str) -> bool {
    svg.as_bytes()
        .windows(b"currentcolor".len())
        .any(|window| window.eq_ignore_ascii_case(b"currentcolor"))
}

/// `sanitizeInlineAgentSvg`: valid XML with an `<svg>` root and a `viewBox`, no
/// scripting, remote references or markup the inline renderer must never trust.
/// Root width and height are removed so the caller controls the drawn size.
pub fn sanitize_svg(svg: &str) -> Option<String> {
    if svg.is_empty() || svg.len() > MAX_ICON_BYTES {
        return None;
    }
    let document = counted_parse(svg).ok()?;
    let root = document.root_element();
    if !root.tag_name().name().eq_ignore_ascii_case("svg") || !root.has_attribute("viewBox") {
        return None;
    }
    const FORBIDDEN: &[&str] = &["script", "foreignobject", "image", "a", "iframe", "object", "embed", "audio", "video", "canvas", "style"];
    for node in document.descendants().filter(roxmltree::Node::is_element) {
        let tag = node.tag_name().name().to_ascii_lowercase();
        if FORBIDDEN.contains(&tag.as_str()) {
            return None;
        }
        for attr in node.attributes() {
            let name = attr.name().to_ascii_lowercase();
            let value = attr.value().trim();
            if name.starts_with("on") || value.contains('\\') {
                return None;
            }
            if (name == "href" || name == "xlink:href") && !value.starts_with('#') {
                return None;
            }
            let lower = value.to_ascii_lowercase();
            if lower.contains("url(") && !local_urls_only(&lower) {
                return None;
            }
        }
    }
    strip_root_dimensions(svg, root.range().start)
}

fn local_urls_only(value: &str) -> bool {
    let mut rest = value;
    while let Some(at) = rest.find("url(") {
        rest = &rest[at + 4..];
        let Some(end) = rest.find(')') else {
            return false;
        };
        let target = rest[..end].trim().trim_matches('"').trim_matches('\'');
        if !target.starts_with('#') {
            return false;
        }
        rest = &rest[end + 1..];
    }
    true
}

fn strip_root_dimensions(svg: &str, start: usize) -> Option<String> {
    let bytes = svg.as_bytes();
    if !bytes.get(start..start + 4)?.eq_ignore_ascii_case(b"<svg") {
        return None;
    }
    let mut end = start + 4;
    let mut quote = None;
    while end < bytes.len() {
        match (quote, bytes[end]) {
            (None, b'"' | b'\'') => quote = Some(bytes[end]),
            (Some(q), c) if c == q => quote = None,
            (None, b'>') => break,
            _ => {}
        }
        end += 1;
    }
    if end >= bytes.len() {
        return None;
    }
    let open = &svg[start..=end];
    let mut spans = Vec::new();
    let mut i = 0;
    let open_bytes = open.as_bytes();
    while i < open.len() {
        if !open_bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let attr_start = i;
        while i < open.len() && open_bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let name_start = i;
        while i < open.len() && !matches!(open_bytes[i], b'=' | b'/' | b'>') && !open_bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let name = &open[name_start..i];
        while i < open.len() && open_bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < open.len() && open_bytes[i] == b'=' {
            i += 1;
            while i < open.len() && open_bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < open.len() && matches!(open_bytes[i], b'"' | b'\'') {
                let q = open_bytes[i];
                i += 1;
                while i < open.len() && open_bytes[i] != q {
                    i += 1;
                }
                i = (i + 1).min(open.len());
            }
        }
        if (name.eq_ignore_ascii_case("width") || name.eq_ignore_ascii_case("height")) && i <= open.len() {
            spans.push((attr_start, i));
        }
    }
    let mut cleaned = String::with_capacity(svg.len());
    cleaned.push_str(&svg[..start]);
    let mut cursor = 0;
    for (from, to) in spans {
        cleaned.push_str(&open[cursor..from]);
        cursor = to;
    }
    cleaned.push_str(&open[cursor..]);
    cleaned.push_str(&svg[end + 1..]);
    Some(cleaned)
}

/// Sanitizes and colours the SVG. A catalog brand replaces `currentColor`;
/// every other single-colour SVG takes the caller's foreground colour.
pub fn prepare_svg(svg: &str, brand: Option<&AgentBrandColor>, fallback: Color, dark: bool) -> Option<String> {
    let svg = sanitize_svg(svg)?;
    let colour = brand.map(|brand| if dark { brand.dark.as_str() } else { brand.light.as_str() });
    let replacement = match (brand.and_then(|brand| brand.gradient.as_ref()), colour) {
        (Some(gradient), _) => {
            let stops = if dark { &gradient.dark } else { &gradient.light };
            let defs = format!(
                "<defs><linearGradient id=\"rune-agent-brand\" x1=\"0\" y1=\"1\" x2=\"1\" y2=\"0\"><stop offset=\"0\" stop-color=\"{}\"/><stop offset=\"1\" stop-color=\"{}\"/></linearGradient></defs>",
                stops[0], stops[1]
            );
            let document = counted_parse(&svg).ok()?;
            let start = document.root_element().range().start;
            let bytes = svg.as_bytes();
            let mut open_end = start + 4;
            let mut quote = None;
            while open_end < bytes.len() {
                match (quote, bytes[open_end]) {
                    (None, b'"' | b'\'') => quote = Some(bytes[open_end]),
                    (Some(q), c) if c == q => quote = None,
                    (None, b'>') => break,
                    _ => {}
                }
                open_end += 1;
            }
            if open_end >= bytes.len() {
                return None;
            }
            let mut out = String::with_capacity(svg.len() + defs.len());
            out.push_str(&svg[..=open_end]);
            out.push_str(&defs);
            out.push_str(&svg[open_end + 1..]);
            return Some(replace_current_color(&out, "url(#rune-agent-brand)"));
        }
        (None, Some(colour)) => colour.to_owned(),
        (None, None) => fallback.hex(),
    };
    Some(replace_current_color(&svg, &replacement))
}

fn replace_current_color(svg: &str, replacement: &str) -> String {
    let needle = b"currentcolor";
    let bytes = svg.as_bytes();
    let mut out = String::with_capacity(svg.len());
    let mut at = 0;
    let mut copied = 0;
    while at + needle.len() <= bytes.len() {
        if bytes[at..at + needle.len()].eq_ignore_ascii_case(needle) {
            out.push_str(&svg[copied..at]);
            out.push_str(replacement);
            at += needle.len();
            copied = at;
        } else {
            at += 1;
        }
    }
    out.push_str(&svg[copied..]);
    out
}

/// The prepared bytes of one SVG content at one scale and colouring. The bytes
/// are resolution-independent, so every drawn size shares one entry.
struct PreparedEntry {
    scale_bits: u32,
    dark: bool,
    brand: Option<AgentBrandColor>,
    fallback: Color,
    bytes: Option<Arc<[u8]>>,
}

/// The shared resolver, async raster cache and host overlay of the app.
///
/// `valid` and `prepared` memoize the XML work by content: without them every
/// frame parsed each custom icon once in resolution and again in preparation,
/// and re-hashed and re-copied the prepared bytes for `ImageCache`. Both are
/// keyed by the SVG text, so an entry is built once no matter how many rows,
/// chips and tabs draw the same agent.
pub struct AgentIcons {
    cache: Option<ImageCache>,
    overrides: Vec<AgentOverride>,
    catalog: AgentIconCatalog,
    valid: RefCell<HashMap<Box<str>, bool>>,
    prepared: RefCell<HashMap<Box<str>, Vec<PreparedEntry>>>,
    /// Glyphs drawn before their decode finished: a view that keeps its drawn glyphs builds
    /// again once [`AgentIcons::revision`] moves.
    pending: RefCell<Vec<Image>>,
    /// Moves when the overlay changes or a pending glyph finishes decoding.
    revision: std::cell::Cell<u64>,
    /// Glyphs drawn now are followed ([`AgentIcons::following`]): only the view that keeps
    /// its glyphs asks, so another view's decodes never move the revision.
    following: std::cell::Cell<bool>,
}

/// How many undecoded glyphs [`AgentIcons::revision`] follows before it moves on its own.
const PENDING_CAP: usize = 64;

impl Default for AgentIcons {
    fn default() -> Self {
        let overrides = bundled_overrides();
        AgentIcons {
            cache: None,
            catalog: AgentIconCatalog::new(&overrides),
            overrides,
            valid: RefCell::new(HashMap::new()),
            prepared: RefCell::new(HashMap::new()),
            pending: RefCell::new(Vec::new()),
            revision: std::cell::Cell::new(0),
            following: std::cell::Cell::new(false),
        }
    }
}

impl AgentIcons {
    /// Construct in app setup with the frame waker Rune gives `AppSpec::setup`.
    pub fn new(wake: rune::Waker) -> Self {
        AgentIcons { cache: Some(ImageCache::new(wake)), ..AgentIcons::default() }
    }

    /// Replace the catalog with the host's `get_acp_agent_overlay` reply.
    pub fn apply_overlay(&mut self, reply: &Value) {
        self.overrides = overlay_overrides(reply);
        self.catalog = AgentIconCatalog::new(&self.overrides);
        self.revision.set(self.revision.get() + 1);
    }

    /// What the glyphs [`AgentIcons::view`] draws depend on beyond its arguments: moves when
    /// the overlay changes or a glyph drawn before its decode finished has decoded since.
    pub fn revision(&self) -> u64 {
        let mut pending = self.pending.borrow_mut();
        let before = pending.len();
        pending.retain(|image| !image.is_ready());
        if pending.len() != before {
            self.revision.set(self.revision.get() + 1);
        }
        self.revision.get()
    }

    /// Whether a followed glyph still decodes, so a snapshot can wait for the real logos.
    pub fn is_decoding(&self) -> bool {
        self.revision();
        !self.pending.borrow().is_empty()
    }

    /// Runs `build` following the undecoded glyphs it draws, for a view that keeps them
    /// across commits and builds again when [`AgentIcons::revision`] moves.
    pub fn following<R>(&self, build: impl FnOnce() -> R) -> R {
        let outer = self.following.replace(true);
        let out = build();
        self.following.set(outer);
        out
    }

    fn track_pending(&self, image: &Image) {
        let mut pending = self.pending.borrow_mut();
        if pending.iter().any(|seen| seen.id() == image.id()) {
            return;
        }
        if pending.len() >= PENDING_CAP {
            // Past the cap nothing is followed: move now so no kept glyph outlives its decode.
            pending.clear();
            self.revision.set(self.revision.get() + 1);
        }
        pending.push(image.clone());
    }

    pub fn catalog(&self) -> &AgentIconCatalog {
        &self.catalog
    }

    pub fn resolve<'a>(&self, input: AgentIconInput<'a>) -> ResolvedAgentIcon {
        resolve(&self.catalog, input)
    }

    /// Resolution whose custom-icon validity checks go through the content-keyed
    /// memo: the first frame parses, later frames only hash the text for the lookup.
    fn resolve_memoized<'a>(&self, input: AgentIconInput<'a>) -> ResolvedAgentIcon {
        resolve_validating(&self.catalog, input, |icon| self.valid_svg(icon))
    }

    fn valid_svg(&self, raw: &str) -> bool {
        if let Some(valid) = self.valid.borrow().get(raw) {
            return *valid;
        }
        let valid = sanitize_svg(raw).is_some();
        let mut memo = self.valid.borrow_mut();
        if memo.len() >= VALID_MEMO_CAP {
            memo.clear();
        }
        memo.insert(raw.into(), valid);
        valid
    }

    /// The sanitized and coloured SVG bytes, prepared once per content, scale and
    /// colouring and shared as one `Arc` afterwards, so a repeat frame neither
    /// reparses nor copies the bytes it hands to `ImageCache`. Invalid SVGs cache
    /// their `None` too, or a bad custom icon would reparse on every frame.
    fn prepared_bytes(&self, raw: &str, brand: Option<&AgentBrandColor>, fallback: Color, dark: bool, scale: f32) -> Option<Arc<[u8]>> {
        let scale_bits = scale.to_bits();
        if let Some(entries) = self.prepared.borrow().get(raw) {
            if let Some(entry) = entries
                .iter()
                .find(|entry| entry.scale_bits == scale_bits && entry.dark == dark && entry.brand.as_ref() == brand && entry.fallback == fallback)
            {
                return entry.bytes.clone();
            }
        }
        let bytes = prepare_svg(raw, brand, fallback, dark).map(|prepared| Arc::<[u8]>::from(prepared.into_bytes()));
        let mut memo = self.prepared.borrow_mut();
        if memo.len() >= PREPARED_MEMO_CAP {
            memo.clear();
        }
        let entries = memo.entry(raw.into()).or_default();
        if entries.len() >= PREPARED_VARIANTS_CAP {
            entries.clear();
        }
        entries.push(PreparedEntry { scale_bits, dark, brand: brand.cloned(), fallback, bytes: bytes.clone() });
        bytes
    }

    /// The glyph at `size` points. A pending decode paints the same letter
    /// fallback an invalid or absent SVG does; a successful decode replaces it.
    pub fn view(&self, t: &Tokens, input: AgentIconInput<'_>, size: f32, scale: f32, fallback_colour: Color, dark: bool) -> El {
        let resolved = self.resolve_memoized(input);
        self.view_with(&resolved, size, scale, fallback_colour, dark, || initial(t, resolved.display_name.as_str(), size))
    }

    /// `AgentGlyph`: the agent's icon, else lucide `Bot` where `view` draws the letter tile.
    pub fn view_or_bot(&self, t: &Tokens, input: AgentIconInput<'_>, size: f32, scale: f32, fallback_colour: Color, dark: bool) -> El {
        self.view_with(&self.resolve_memoized(input), size, scale, fallback_colour, dark, || bot(t, size))
    }

    fn view_with(&self, resolved: &ResolvedAgentIcon, size: f32, scale: f32, fallback_colour: Color, dark: bool, fallback: impl FnOnce() -> El) -> El {
        if let Some((raw, cache)) = resolved.svg.as_ref().zip(self.cache.as_ref()) {
            if let Some(prepared) = self.prepared_bytes(raw, resolved.brand_color.as_ref(), fallback_colour, dark, scale) {
                let image = cache.svg(prepared, size, scale);
                // One read: a decode finishing between two would leave a fallback nobody follows.
                let ready = image.is_ready();
                if ready && image.error().is_none() {
                    return el()
                        .size(size, size)
                        .shrink()
                        .a11y_hidden()
                        .pixels_fit(image.pixels(), SurfaceFit::Fit);
                }
                if !ready && self.following.get() {
                    self.track_pending(&image);
                }
                return el()
                    .size(size, size)
                    .shrink()
                    .a11y_hidden()
                    .child(fallback())
                    .child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).pixels_fit(image.pixels(), SurfaceFit::Fit));
            }
        }
        fallback()
    }
}

/// The generic agent glyph (`Bot`, `text-foreground/80`).
pub fn bot(t: &Tokens, size: f32) -> El {
    rune::icon(&theme::icons::BOT, size).color(t.colors.foreground.alpha(0.8)).a11y_hidden()
}

/// The letter-initial fallback (`bg-foreground/10`, uppercase).
pub fn initial(t: &Tokens, name: &str, size: f32) -> El {
    let letter = name
        .chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().next().unwrap_or(c))
        .unwrap_or('?');
    row()
        .size(size, size)
        .center()
        .shrink()
        .radius((size / 4.0).min(4.0))
        .fill(t.colors.foreground.alpha(0.1))
        .a11y_hidden()
        .child(
            text(letter.to_string())
                .font(sans((size * 0.55).max(7.0), 600.0, size * 0.72))
                .color(t.colors.foreground),
        )
}

/// A standalone view when no shared `AgentIcons` cache is available. Tests and
/// pure model callers use it; production passes `State::agent_icons`.
pub fn fallback_view(t: &Tokens, input: AgentIconInput<'_>, size: f32) -> El {
    AgentIcons::default().view(t, input, size, 1.0, t.colors.foreground, true)
}

/// `fallback_view` that ends at `Bot` instead of the letter tile (`AgentGlyph`).
pub fn fallback_view_or_bot(t: &Tokens, input: AgentIconInput<'_>, size: f32) -> El {
    AgentIcons::default().view_or_bot(t, input, size, 1.0, t.colors.foreground, true)
}
