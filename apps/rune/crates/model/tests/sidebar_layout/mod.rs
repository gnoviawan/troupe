//! Replays the sidebar layout vectors (`tools/parity/vectors/stores/sidebar-layout.ts`)
//! against `model::sidebar_layout`: `apply` runs an op, `parse`, `prune` and
//! `fromProjectPrefs` replace the record, and the queries read it.

use model::Effect;
use model::sidebar_layout::ops::ChatBlock;
use model::sidebar_layout::view_options;
use model::sidebar_layout::{
    self, Chat, Layout, Live, Op, PrefsGroup, StoreGroup, arrangement_from_groups, chat_drop_bounds, chat_move_blocks, from_project_prefs,
    implied_key, is_project_expanded, key_between, layout_chats, layout_projects, ordered_chat_ids, plan_chat_move,
    plan_chat_pin, plan_chat_place, project_arrangement, spread_keys,
};
use serde_json::{Value, json};

use crate::Store;
use crate::common::{Replay, parse, to_value};

pub struct SidebarLayout;

fn arg(event: &Value, index: usize) -> &Value {
    &event["args"][index]
}

fn text(event: &Value, index: usize) -> Result<String, String> {
    arg(event, index).as_str().map(str::to_string).ok_or_else(|| format!("argument {index} is not a string"))
}

fn number(event: &Value, index: usize) -> Result<f64, String> {
    arg(event, index).as_f64().ok_or_else(|| format!("argument {index} is not a number"))
}

impl Store for SidebarLayout {
    type State = Layout;

    fn setup(_: &Value, initial: &Value) -> Result<Layout, String> {
        Ok(sidebar_layout::parse(initial))
    }

    fn step(state: &mut Layout, event: &Value, _: &mut Replay) -> Result<(Vec<Effect>, Option<Value>), String> {
        match event["action"].as_str().unwrap_or_default() {
            "apply" => sidebar_layout::apply(state, &parse::<Op>(arg(event, 0))?),
            "parse" => *state = sidebar_layout::parse(arg(event, 0)),
            "prune" => sidebar_layout::prune(state, &parse::<Live>(arg(event, 0))?),
            "fromProjectPrefs" => {
                *state = from_project_prefs(&parse::<Vec<PrefsGroup>>(arg(event, 0))?, &parse::<Vec<String>>(arg(event, 1))?);
            }
            "applyPlan" => {
                let (project, chats, id) = (text(event, 1)?, parse::<Vec<Chat>>(arg(event, 2))?, text(event, 3)?);
                let ops = match text(event, 0)?.as_str() {
                    "pin" => plan_chat_pin(state, &project, &chats, &id, arg(event, 4).as_bool().ok_or("pin flag")?)
                        .map(|op| vec![op]),
                    "place" => {
                        let place = arg(event, 4);
                        let to = parse::<ChatBlock>(&place[0])?;
                        let index = place[1].as_i64().ok_or("index")?;
                        plan_chat_place(state, &project, &chats, &id, to, index, place[2].as_str())
                    }
                    _ => plan_chat_move(state, &project, &chats, &id, arg(event, 4).as_i64().ok_or("step")?),
                };
                for op in ops.unwrap_or_default() {
                    sidebar_layout::apply(state, &op);
                }
            }
            other => return Err(format!("no sidebar-layout action {other}")),
        }
        Ok((Vec::new(), None))
    }

    fn query(state: &Layout, event: &Value) -> Result<Value, String> {
        Ok(match event["action"].as_str().unwrap_or_default() {
            "keyBetween" => {
                let lower = arg(event, 0).as_str();
                let upper = arg(event, 1).as_str();
                key_between(lower, upper).map_or_else(|| json!({ "error": "invalid bounds" }), |key| json!(key))
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            "spreadKeys" => json!(spread_keys(number(event, 0)? as usize)),
            "impliedKey" => json!(implied_key(number(event, 0)?)),
            "layoutProjects" => to_value(&layout_projects(state, &parse::<Vec<String>>(arg(event, 0))?)),
            "isExpanded" => {
                let active = arg(event, 1).as_str();
                json!(is_project_expanded(state, &text(event, 0)?, active))
            }
            "projectArrangement" => to_value(&project_arrangement(state, &parse::<Vec<String>>(arg(event, 0))?)),
            "arrangementFromGroups" => to_value(&arrangement_from_groups(
                &parse::<Vec<StoreGroup>>(arg(event, 0))?,
                &parse::<Vec<String>>(arg(event, 1))?,
            )),
            "planChatPin" => to_value(&plan_chat_pin(
                state,
                &text(event, 0)?,
                &parse::<Vec<Chat>>(arg(event, 1))?,
                &text(event, 2)?,
                arg(event, 3).as_bool().ok_or("pin flag")?,
            )),
            "planChatMove" => to_value(&plan_chat_move(
                state,
                &text(event, 0)?,
                &parse::<Vec<Chat>>(arg(event, 1))?,
                &text(event, 2)?,
                arg(event, 3).as_i64().ok_or("step")?,
            )),
            "planChatPlace" => to_value(&plan_chat_place(
                state,
                &text(event, 0)?,
                &parse::<Vec<Chat>>(arg(event, 1))?,
                &text(event, 2)?,
                parse::<ChatBlock>(arg(event, 3))?,
                arg(event, 4).as_i64().ok_or("index")?,
                arg(event, 5).as_str(),
            )),
            "orderedChatIds" => json!(ordered_chat_ids(state, &text(event, 0)?, &parse::<Vec<Chat>>(arg(event, 1))?)),
            "filter" => to_value(&sidebar_layout::filter::matches(
                &sidebar_layout::filter::normalize(&text(event, 0)?),
                &parse::<sidebar_layout::filter::FilterProject>(arg(event, 1))?,
            )),
            "layoutChats" => to_value(&layout_chats(state, &text(event, 0)?, &parse::<Vec<Chat>>(arg(event, 1))?)),
            "chatMoveBlocks" => {
                json!(chat_move_blocks(&layout_chats(state, &text(event, 0)?, &parse::<Vec<Chat>>(arg(event, 1))?)))
            }
            "railView" => to_value(&view_options::rail_view(Some(state))),
            "compareNames" => json!(view_options::compare_names(&text(event, 0)?, &text(event, 1)?) as i8),
            "sortProjectIds" => json!(view_options::sort_project_ids(
                &parse::<Vec<view_options::SortableProject>>(arg(event, 0))?,
                parse::<view_options::ProjectSort>(arg(event, 1))?,
            )),
            "sortChatLayout" => to_value(&view_options::sort_chat_layout(
                layout_chats(state, &text(event, 0)?, &parse::<Vec<Chat>>(arg(event, 1))?),
                parse::<view_options::ChatSort>(arg(event, 2))?,
                &parse::<Vec<view_options::SortableChat>>(arg(event, 1))?,
            )),
            "holdOrder" => json!(view_options::hold_order(
                &parse::<Vec<String>>(arg(event, 0))?,
                &parse::<Vec<String>>(arg(event, 1))?,
            )),
            "matchShow" => to_value(&view_options::match_show(
                parse::<view_options::Show>(arg(event, 0))?,
                &parse::<Vec<view_options::ShowChat>>(arg(event, 1))?,
                arg(event, 2).as_str(),
            )),
            #[allow(clippy::cast_possible_truncation)]
            "dropBounds" => to_value(&chat_drop_bounds(
                state,
                &parse::<Vec<Chat>>(arg(event, 0))?,
                number(event, 1)? as i64,
            )),
            other => return Err(format!("no sidebar-layout read {other}")),
        })
    }
}
