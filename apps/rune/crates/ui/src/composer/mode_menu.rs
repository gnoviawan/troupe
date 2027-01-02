//! The mode chip's menu (`ModeMenuList`): the modes grouped by how much they let the agent do
//! without asking, each with its glyph, name and description, the current one filled.

use rune::El;
use theme::Tokens;

use super::controls::{ControlAct, ModeRow, ModeView, OnControl, Risk, mode_kind};
use crate::overlay::{Menu, MenuItem, Placement};

/// The group's heading. The warning ink and a divider name the dangerous group instead.
fn heading(risk: Risk, agent: Option<&str>) -> Option<String> {
    match risk {
        Risk::Ask => Some("Ask first".into()),
        Risk::Act => Some(agent.map_or_else(|| "Let the agent act".into(), |a| format!("Let {a} act"))),
        Risk::Danger => None,
        Risk::Other => Some("Other modes".into()),
    }
}

/// What the agent says about the mode; a dangerous one always ends with a warning.
fn description(mode: &ModeRow, risk: Risk) -> Option<String> {
    let said = mode.description.as_deref().map(str::trim).filter(|d| !d.is_empty());
    if risk != Risk::Danger {
        return said.map(str::to_owned);
    }
    Some(match said {
        None => "Use with care.".to_owned(),
        Some(d) => format!("{d}{} Use with care.", if d.ends_with(['.', '!', '?']) { "" } else { "." }),
    })
}

pub(super) fn mode_menu<S: 'static>(
    t: &Tokens,
    key: &str,
    view: &ModeView,
    placement: Placement,
    on: &OnControl<S>,
    layer: &mut Vec<El>,
    trigger: El,
) -> El {
    let risks = [Risk::Ask, Risk::Act, Risk::Danger, Risk::Other];
    let groups: Vec<(Risk, Vec<&ModeRow>)> = risks
        .into_iter()
        .map(|risk| (risk, view.modes.iter().filter(|m| mode_kind(&m.id).0 == risk).collect::<Vec<_>>()))
        .filter(|(_, modes)| !modes.is_empty())
        .collect();
    let close = on.clone();
    let mut menu = Menu::new(format!("{key}-mode"))
        .name("Mode")
        .width(320.0)
        .panel()
        .placement(placement)
        .open(view.open)
        .on_close(move |s: &mut S| close(s, ControlAct::ModeMenu(false)));
    if view.opencode {
        return super::opencode_modes::fill(menu, view, on).build(t, layer, trigger);
    }
    for (n, (risk, modes)) in groups.iter().enumerate() {
        menu = match heading(*risk, view.agent_name.as_deref()) {
            Some(heading) if groups.len() > 1 => menu.label(heading),
            None if n > 0 => menu.separator(),
            _ => menu,
        };
        for mode in modes {
            let (pick, id) = (on.clone(), mode.id.clone());
            let mut item = MenuItem::new(mode.name.clone())
                .icon(mode_kind(&mode.id).1)
                .picked(mode.id == view.current)
                .on_select(move |s: &mut S| pick(s, ControlAct::Mode(id.clone())));
            if let Some(d) = description(mode, *risk) {
                item = item.description(d);
            }
            menu = menu.item(if *risk == Risk::Danger { item.caution() } else { item });
        }
    }
    menu.build(t, layer, trigger)
}
