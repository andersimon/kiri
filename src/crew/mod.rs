//! The agent crew: five roles a person hands work to with `@role`, each in a chat of its own with the AI and model chosen
//! for it. Here is what needs no window: who the roles are, what is saved, and what is said and allowed (`typed`, `tell`,
//! `guard`). The handoff is in `taller/crew.rs` and `conversacion/crew.rs`, and the panel in `taller/crew_panel.rs`.

#[allow(dead_code)]
pub mod broker;
pub mod guard;
pub mod route;
pub mod tell;
pub mod typed;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::guardado::Gusto;
use crate::ias::Ia;
use crate::motor::Modelo;

/// How every no of kiri's to a role starts.
pub const KIRI_SAID_NO: &str = "kiri said no.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Plan,
    Code,
    Web,
    Scout,
    Review,
}

impl Role {
    pub const ALL: [Self; 5] = [Self::Plan, Self::Code, Self::Web, Self::Scout, Self::Review];

    pub fn name(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Code => "code",
            Self::Web => "web",
            Self::Scout => "scout",
            Self::Review => "review",
        }
    }

    /// `@review`.
    pub fn sign(self) -> String {
        format!("@{}", self.name())
    }

    /// Where the line that says what it does is, in `locales/`.
    pub fn does(self) -> String {
        format!("crew.does.{}", self.name())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    #[default]
    General,
    Security,
    Design,
    Awwwards,
}

impl Profile {
    pub const ALL: [Self; 4] = [Self::General, Self::Security, Self::Design, Self::Awwwards];

    pub fn name(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Security => "security",
            Self::Design => "design",
            Self::Awwwards => "awwwards",
        }
    }
}

/// What the person has chosen for the crew. A role with no slot goes with the AI and model of the chat that asks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crew {
    pub slots: BTreeMap<Role, Gusto>,
    /// The one of `@review`.
    pub profile: Profile,
    /// A role's own effort, independent of its model. A key that is there wins even when its value is `None` (Off),
    /// so a role on the chat's AI and model can still choose how much it thinks.
    pub efforts: BTreeMap<Role, Option<String>>,
}

impl Crew {
    pub fn gusto(&self, role: Role, caller: Gusto) -> Gusto {
        let mut gusto = self.slots.get(&role).cloned().unwrap_or(caller);
        if let Some(effort) = self.efforts.get(&role) {
            gusto.esfuerzo = effort.clone();
        }
        gusto
    }

    pub fn profile_of(&self, role: Role) -> Profile {
        if role == Role::Review { self.profile } else { Profile::General }
    }

    /// What the person set for that role's effort: absent when it is not overridden, `Some(None)` for Off.
    pub fn effort_override(&self, role: Role) -> Option<Option<&str>> {
        self.efforts.get(&role).map(|effort| effort.as_deref())
    }

    /// The effort shown for a role, taking the independent override before the model's own saved effort.
    pub fn shown_effort(&self, role: Role) -> Option<String> {
        match self.effort_override(role) {
            Some(effort) => effort.map(String::from),
            None => self.slots.get(&role).and_then(|slot| slot.esfuerzo.clone()),
        }
    }
}

/// What a role's chat hangs from, saved with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hang {
    /// The chat that asks it.
    pub of: u64,
    pub role: Role,
    /// The profile it was last told.
    #[serde(default)]
    pub told: Profile,
    /// Whether its session has been told its job: a new session has not.
    #[serde(default)]
    pub job_told: bool,
    /// The model and effort last said at the tail of its session, so a change is told with an update block.
    #[serde(default)]
    pub config_told: bool,
    #[serde(default)]
    pub told_model: Option<String>,
    #[serde(default)]
    pub told_effort: Option<String>,
}

/// A slot for each role among Claude's models, paid with the person's account and never with a key. A role whose model is
/// not in the list gets none.
pub fn suggested(models: &[Modelo]) -> BTreeMap<Role, Gusto> {
    let wanted = [
        (Role::Plan, "opus", Some("high")),
        (Role::Code, "sonnet", Some("high")),
        (Role::Web, "sonnet", Some("medium")),
        (Role::Scout, "haiku", None),
        (Role::Review, "opus", Some("high")),
    ];
    wanted
        .into_iter()
        .filter_map(|(role, family, effort)| {
            let model = models.iter().find(|model| {
                !model.antiguo && model.valor != "default" && format!("{} {}", model.valor, model.nombre).to_lowercase().contains(family)
            })?;
            let effort = effort.filter(|effort| model.esfuerzos.iter().any(|one| one == effort));
            let gusto = Gusto { ia: Ia::Claude, modelo: Some(model.valor.clone()), esfuerzo: effort.map(Into::into), clave_de: None };
            Some((role, gusto))
        })
        .collect()
}

/// Whether a settings file of an AI's has the decepticon tools in it.
pub fn has_decepticon(settings: &str) -> bool {
    let read: serde_json::Value = serde_json::from_str(settings).unwrap_or_default();
    let servers = read["mcpServers"].as_object();
    servers.is_some_and(|servers| servers.keys().any(|name| name.to_lowercase().contains("decepticon")))
}

/// The order of the side bar: each role's chat right under the one that asks it. Each thread is its number and whom it
/// hangs from; what hangs from one that is not there stays where it was.
pub fn under_their_callers(threads: &[(u64, Option<u64>)]) -> Vec<u64> {
    let here = |id: u64| threads.iter().any(|(one, of)| *one == id && of.is_none());
    let mut order = vec![];
    for (id, of) in threads {
        if of.is_some_and(here) {
            continue;
        }
        order.push(*id);
        order.extend(threads.iter().filter(|(_, of)| *of == Some(*id)).map(|(hung, _)| *hung));
    }
    order
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_is_saved_loads_back_and_an_older_file_has_none() {
        let older: Crew = serde_json::from_value(json!({})).unwrap();
        assert_eq!(older, Crew::default());
        let caller = Gusto { ia: Ia::Codex, modelo: Some("m".into()), esfuerzo: None, clave_de: None };
        assert_eq!(older.gusto(Role::Plan, caller.clone()), caller);
        let mut crew = Crew { profile: Profile::Security, ..Default::default() };
        crew.slots.insert(Role::Review, Gusto { ia: Ia::Claude, esfuerzo: Some("high".into()), ..caller.clone() });
        crew.efforts.insert(Role::Plan, Some("low".into()));
        crew.efforts.insert(Role::Scout, None);
        let back: Crew = serde_json::from_value(serde_json::to_value(&crew).unwrap()).unwrap();
        assert_eq!(back, crew);
        assert_eq!((back.profile_of(Role::Review), back.profile_of(Role::Code)), (Profile::Security, Profile::General));
        assert_eq!(back.gusto(Role::Review, caller.clone()).ia, Ia::Claude);
        // A role with no slot still takes its own effort, and Off clears what the chat would have used.
        assert_eq!(back.gusto(Role::Plan, caller.clone()).esfuerzo.as_deref(), Some("low"));
        assert_eq!(back.gusto(Role::Scout, Gusto { esfuerzo: Some("max".into()), ..caller.clone() }).esfuerzo, None);
        assert_eq!(back.effort_override(Role::Scout), Some(None));
        assert_eq!(back.shown_effort(Role::Review).as_deref(), Some("high"));
    }

    #[test]
    fn suggested_takes_only_models_in_the_list_and_never_a_key() {
        let model = |valor: &str, nombre: &str| Modelo {
            valor: valor.into(),
            nombre: nombre.into(),
            esfuerzos: vec!["medium".into(), "high".into()],
            ..Default::default()
        };
        let slots = suggested(&[model("opus", "Opus 5.6"), model("claude-sonnet-5-6", "Sonnet 5.6")]);
        assert_eq!(slots.keys().copied().collect::<Vec<_>>(), [Role::Plan, Role::Code, Role::Web, Role::Review]);
        assert_eq!(slots[&Role::Web].esfuerzo.as_deref(), Some("medium"));
        assert!(slots.values().all(|gusto| gusto.clave_de.is_none() && gusto.ia == Ia::Claude));
        assert!(suggested(&[]).is_empty());
    }

    #[test]
    fn the_side_bar_puts_each_under_its_caller() {
        let threads = [(5, Some(2)), (4, None), (3, Some(9)), (2, None), (1, Some(2))];
        assert_eq!(under_their_callers(&threads), [4, 3, 2, 5, 1]);
        assert!(has_decepticon(r#"{"mcpServers":{"Decepticon":{}}}"#));
        assert!(!has_decepticon(r#"{"mcpServers":{}}"#));
    }
}
