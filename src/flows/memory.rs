//! What is remembered for each project: what is being made there, how the person wants to work and in which steps they
//! changed the model. It lives inside Lup's memory (`guardado.rs`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Task, Way};
use crate::guardado::{Gusto, los_conocidos, si_se_conoce};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectFlow {
    pub project: PathBuf,
    /// With none, Lup works as usual.
    #[serde(default, deserialize_with = "si_se_conoce", skip_serializing_if = "Option::is_none")]
    pub task: Option<Task>,
    #[serde(default, deserialize_with = "si_se_conoce")]
    pub way: Way,
    /// Only the steps whose model was changed: the others go with the default, whatever it is by then.
    #[serde(default, deserialize_with = "los_conocidos", skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<StepPick>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepPick {
    /// The key of the step, which does not change when its name does.
    pub step: String,
    pub pick: Gusto,
}

impl ProjectFlow {
    fn new(project: PathBuf) -> Self {
        Self { project, task: None, way: Way::default(), changed: vec![] }
    }

    pub fn pick(&self, step: &str) -> Option<&Gusto> {
        self.changed.iter().find(|one| one.step == step).map(|one| &one.pick)
    }

    /// With no pick, the step goes back to the default.
    pub fn set_pick(&mut self, step: &str, pick: Option<Gusto>) {
        self.changed.retain(|one| one.step != step);
        if let Some(pick) = pick {
            self.changed.push(StepPick { step: step.into(), pick });
        }
    }
}

/// What is noted for that project, if anything.
pub fn find<'a>(all: &'a [ProjectFlow], project: &Path) -> Option<&'a ProjectFlow> {
    all.iter().find(|one| one.project == project)
}

/// The same, to change it. If there was nothing, it starts from scratch.
pub fn edit<'a>(all: &'a mut Vec<ProjectFlow>, project: &Path) -> &'a mut ProjectFlow {
    let at = all.iter().position(|one| one.project == project).unwrap_or_else(|| {
        all.push(ProjectFlow::new(project.to_path_buf()));
        all.len() - 1
    });
    &mut all[at]
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;

    use super::*;
    use crate::guardado::{Cuaderno, Memoria};
    use crate::ias::Ia;

    fn opus() -> Gusto {
        Gusto { modelo: Some("opus".into()), esfuerzo: Some("high".into()), ..Gusto::de_serie(Ia::Claude) }
    }

    #[test]
    fn each_project_keeps_its_own() {
        let mut all = vec![];
        let (one, other) = (Path::new("C:\\one"), Path::new("C:\\other"));
        edit(&mut all, one).task = Some(Task::Web);
        edit(&mut all, one).way = Way::Everything;
        edit(&mut all, one).set_pick("web.styles", Some(opus()));
        edit(&mut all, other).task = Some(Task::Video);
        let kept = find(&all, one).unwrap();
        assert_eq!((kept.task, kept.way, kept.pick("web.styles")), (Some(Task::Web), Way::Everything, Some(&opus())));
        let kept = find(&all, other).unwrap();
        assert_eq!((kept.task, kept.way, kept.changed.len()), (Some(Task::Video), Way::KeyPoints, 0));
        assert_eq!(all.len(), 2);
        assert_eq!(find(&all, Path::new("C:\\third")), None);
        // With no pick, the step goes back to the default.
        edit(&mut all, one).set_pick("web.styles", None);
        assert_eq!(find(&all, one).unwrap().pick("web.styles"), None);
    }

    #[test]
    fn it_comes_back_as_it_was_saved() {
        let folder = std::env::temp_dir().join(format!("lup-flows-{}", std::process::id()));
        let mut memory = Memoria::default();
        let kept = edit(&mut memory.flows, Path::new("C:\\ñu"));
        (kept.task, kept.way) = (Some(Task::Design), Way::YouDoIt);
        kept.set_pick("design.refine", Some(opus()));
        edit(&mut memory.flows, Path::new("C:\\no-flow")).way = Way::Everything;
        let (mut notebook, _) = Cuaderno::abre(folder.clone());
        notebook.guarda(&memory);
        assert_eq!(Cuaderno::abre(folder.clone()).1.flows, memory.flows);
        fs::remove_dir_all(folder).ok();
    }

    #[test]
    fn an_old_memory_without_the_field_loads_the_same() {
        let old: Memoria = serde_json::from_value(json!({"letra": 17.0, "modo": "plan"})).unwrap();
        assert_eq!((old.letra, old.modo.as_str(), old.flows.len()), (17., "plan", 0));
    }

    #[test]
    fn what_is_unknown_does_not_take_the_rest_with_it() {
        let memory: Memoria = serde_json::from_value(json!({"letra": 17.0, "flows": [
            {"project": "C:\\one", "task": "Games", "way": "Flying", "changed": [
                {"step": "web.styles", "pick": {"ia": "Newer"}},
                {"step": "games.level", "pick": {"ia": "Claude", "modelo": "opus"}},
                7,
            ]},
            7,
            {"project": "C:\\two", "task": "Web", "way": "Everything"},
        ]}))
        .unwrap();
        assert_eq!((memory.letra, memory.flows.len()), (17., 2));
        let one = find(&memory.flows, Path::new("C:\\one")).unwrap();
        assert_eq!((one.task, one.way, one.changed.len()), (None, Way::KeyPoints, 1));
        assert_eq!(one.pick("games.level").and_then(|pick| pick.modelo.as_deref()), Some("opus"));
        let two = find(&memory.flows, Path::new("C:\\two")).unwrap();
        assert_eq!((two.task, two.way), (Some(Task::Web), Way::Everything));
    }
}
