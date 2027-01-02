//! The slash menu's config and mode rows (`buildSlashSections`' config/mode part and
//! `useChatComposer.handleSelect`): the agent's session options (Model, Thinking Level, ...) or
//! its legacy modes, listed after the skills and commands. A pick clears the `/` token and sets
//! the option through the same path as the selector's footer and the mode chip.

use std::ops::Range;

use model::selector as sel;
use rune::Tx;
use serde_json::Value;
use ui::composer::controls::ControlAct;
use ui::composer::menu::{self, Row, Section};

use crate::State;
use crate::composer::Host;

impl State {
    /// The config and mode sections the slash menu lists for `host`; none while the composer
    /// is locked (`controlsDisabled` / `!optionsInteractive`), and none in a crew member's message
    /// box, whose settings are in About them.
    pub(crate) fn slash_option_sections(&self, host: &Host, query: &str) -> Vec<Section> {
        let teammate = matches!(host, Host::Chat(id) if self.crew_home_member(id).or_else(|| self.crew_member_for_chat(id)).is_some());
        if teammate || self.composer_locked(host) {
            return Vec::new();
        }
        let ctx = self.selector_ctx(host);
        if self.opencode_host(host) {
            return self.opencode_slash_sections(host, &ctx, query);
        }
        menu::option_sections(&ctx.options, &ctx.effective_values(), ctx.modes.as_ref(), query)
    }

    /// A config or mode row: drop the `/` token, then set the option or mode.
    pub(crate) fn slash_option_pick(&mut self, host: &Host, range: Range<usize>, row: &Row, tx: &mut Tx) {
        let draft = self.draft_mut(host);
        draft.edit.set_selection(range.start, range.end);
        draft.edit.insert("");
        draft.reset_panels();
        draft.highlight = 0;
        self.composer_changed(host);
        tx.focus(format!("{}-field", host.key()), true);
        if ui::composer::opencode_slash::opens_models(row) {
            return self.opencode_open_models(host, tx);
        }
        match row {
            Row::Config { config_id, value_id, .. } => {
                let ctx = self.selector_ctx(host);
                let option = ctx.options.iter().find(|o| o.get("id").and_then(Value::as_str) == Some(config_id.as_str()));
                let Some(wire) = option.and_then(|o| sel::wire_config_value(o, value_id)) else {
                    log::warn!("[composer] the slash menu picked an option the agent no longer lists");
                    return;
                };
                log::info!("[composer] the slash menu set a session option");
                self.selector_set_option(host, config_id, wire);
            }
            Row::Mode { mode_id, .. } => {
                log::info!("[composer] the slash menu set a mode");
                self.composer_control(host, ControlAct::Mode(mode_id.clone()));
            }
            _ => {}
        }
    }
}
