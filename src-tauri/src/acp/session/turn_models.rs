//! The model selected in each session. Usage stats count a turn under it when
//! the agent does not name the models that ran. A turn of a session that is not
//! here is not counted.

use std::collections::HashMap;

use agent_client_protocol::schema::v1::SessionConfigOption;

use crate::acp::events::{models_from_config_options, SessionModelState};
use crate::telemetry::model_kind::ModelKind;

#[derive(Default)]
pub(crate) struct TurnModels(HashMap<String, ModelKind>);

impl TurnModels {
    /// Count the turns of `session_id` from now on. An agent that lists no
    /// models counts as `custom`.
    pub(crate) fn track(&mut self, session_id: &str, models: Option<&SessionModelState>) {
        let model = models.map_or(ModelKind::Custom, |models| {
            ModelKind::of_model_id(&models.current_model_id)
        });
        self.0.insert(session_id.to_string(), model);
    }

    pub(crate) fn switch(&mut self, session_id: &str, model_id: &str) {
        if let Some(model) = self.0.get_mut(session_id) {
            *model = ModelKind::of_model_id(model_id);
        }
    }

    /// Take the current model from a changed option list, if it names one.
    pub(crate) fn note_options(&mut self, session_id: &str, options: &[SessionConfigOption]) {
        if let Some(models) = models_from_config_options(Some(options)) {
            self.switch(session_id, &models.current_model_id);
        }
    }

    pub(crate) fn get(&self, session_id: &str) -> Option<ModelKind> {
        self.0.get(session_id).copied()
    }

    pub(crate) fn forget(&mut self, session_id: &str) {
        self.0.remove(session_id);
    }
}
