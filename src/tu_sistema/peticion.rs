//! «Que lo haga una IA»: de una frase, la petición entera, con el formato y el sitio que tocan. Se deja escrita en un
//! hilo nuevo y no se manda: la persona la lee, la cambia y elige con qué modelo.

use super::cosas::{self, Clase};
use super::{Donde, Sitios};
use crate::ias::Ia;

/// Dónde cuenta cada IA cómo se escriben: así quien lo haga lo mira, y no se lo inventa.
fn su_guia(clase: Clase, ia: Ia) -> &'static str {
    match (ia, clase) {
        (Ia::Claude, Clase::Agente) => "https://code.claude.com/docs/en/sub-agents",
        (Ia::Claude, Clase::Gancho) => "https://code.claude.com/docs/en/hooks",
        (Ia::Claude, _) => "https://code.claude.com/docs/en/skills",
        (Ia::Codex, Clase::Agente) => "https://learn.chatgpt.com/docs/agent-configuration/subagents",
        (Ia::Codex, _) => "https://learn.chatgpt.com/docs/build-skills",
        (Ia::OpenCode, Clase::Agente) => "https://opencode.ai/docs/agents",
        (Ia::OpenCode, Clase::Orden) => "https://opencode.ai/docs/commands",
        (Ia::OpenCode, _) => "https://opencode.ai/docs/skills",
        (Ia::Copilot, Clase::Agente) => {
            "https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/create-custom-agents-for-cli"
        }
        (Ia::Copilot, _) => "https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-skills",
        (Ia::Gemini, Clase::Agente) => "https://github.com/google-gemini/gemini-cli/blob/main/docs/core/subagents.md",
        (Ia::Gemini, Clase::Orden) => {
            "https://github.com/google-gemini/gemini-cli/blob/main/docs/cli/custom-commands.md"
        }
        (Ia::Gemini, _) => "https://github.com/google-gemini/gemini-cli/blob/main/docs/cli/skills.md",
        (Ia::Antigravity, Clase::Agente) => "https://antigravity.google/docs/subagents",
        (Ia::Antigravity, _) => "https://antigravity.google/docs/skills",
        (Ia::Grok, _) => {
            "https://github.com/xai-org/grok-build/tree/main/crates/codegen/xai-grok-pager/docs/user-guide"
        }
        (Ia::KiriAgent | Ia::Terminal, _) => "",
    }
}

/// Qué tiene que cumplir, además de hacer lo que se pide.
fn que_cumpla(clase: Clase) -> &'static [&'static str] {
    match clase {
        Clase::Habilidad => &[
            "The description says what it does and when to use it, in the words I would use: that is how it gets decided whether it is needed.",
            "Short: the steps and what not to do. Anything long goes in another file beside it.",
        ],
        Clase::Orden => &["It says what to do with what I type after the name, and what to do if I type nothing."],
        Clase::Agente => &[
            "The description says when to hand it work.",
            "It can only use what it needs. If reading is enough, it cannot write.",
            "It ends by saying what it found and where.",
        ],
        Clase::Gancho => &[
            "It is fast, and if it fails it does not leave what was being done half done.",
            "Leave it written but not set up. Show me which line has to be added to the settings and do not add it until I say yes.",
        ],
        Clase::Script => &[
            "It works on Windows with what is already on this computer. If something had to be installed, tell me first.",
            "It starts with a comment saying what it does and how to use it.",
            "If something fails it says so clearly. It does not delete or overwrite anything without asking.",
        ],
    }
}

/// The request is written in English whatever the screen speaks, so what it calls each kind is here and not in `locales/`.
fn kind_name(clase: Clase) -> &'static str {
    match clase {
        Clase::Habilidad => "a skill",
        Clase::Orden => "a command",
        Clase::Agente => "an agent",
        Clase::Gancho => "a hook",
        Clase::Script => "a script",
    }
}

pub fn escribe(clase: Clase, ia: Option<Ia>, donde: Donde, sitios: &Sitios, quiero: &str) -> String {
    let quiero = quiero.trim();
    let para = ia.map(|ia| format!(" for {}", ia.nombre())).unwrap_or_default();
    let mut lineas = vec![
        format!("Make me {}{para} that does this:", kind_name(clase)),
        String::new(),
        quiero.to_string(),
        String::new(),
    ];
    if let Some(ruta) = cosas::sitio(clase, ia, donde, sitios, "name") {
        let ruta = sitios.en_corto(&ruta);
        let alcance = match donde {
            Donde::ParaTodo => "It is for all my projects",
            Donde::Proyecto => "It is only for this project",
        };
        lineas.push(format!("- {alcance}. It goes in `{ruta}`: replace \"name\" with a short one, in lowercase with hyphens."));
    }
    if let Some(ia) = ia {
        lineas.push(format!("- The format is described at {}. Read it before writing.", su_guia(clase, ia)));
    }
    lineas.extend(que_cumpla(clase).iter().map(|una| format!("- {una}")));
    lineas.push("- First check whether there is already something similar, so it is not made twice.".into());
    lineas.push("- Do not write any key inside it. If one is needed, have it read from a variable.".into());
    lineas.push("- Test it before saying it is ready, and tell me in two sentences how to use it.".into());
    lineas.push(String::new());
    lineas.push("Talk to me in the language I used above, and write what I will read in it too.".into());
    lineas.join("\n")
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::path::Path;

    #[test]
    fn la_peticion_lleva_lo_que_hace_falta() {
        let sitios = Sitios::de(Path::new(r"C:\casa"), Path::new(r"C:\casa\obra"));
        let dicha =
            escribe(Clase::Habilidad, Some(Ia::Codex), Donde::Proyecto, &sitios, "  buscar clientes por ciudad\n");
        assert!(dicha.starts_with("Make me a skill for Codex that does this:\n\nbuscar clientes por ciudad\n\n- It is only for this project."), "{dicha}");
        assert!(dicha.contains("`.agents/skills/name/SKILL.md`"), "{dicha}");
        assert!(dicha.ends_with("\n\nTalk to me in the language I used above, and write what I will read in it too."), "{dicha}");
        assert!(dicha.contains("https://learn.chatgpt.com/"));
        let script = escribe(Clase::Script, None, Donde::ParaTodo, &sitios, "buscar en internet");
        assert!(
            script.starts_with("Make me a script that does this:") && script.contains("`~/scripts/name.ps1`"),
            "{script}"
        );
        assert!(
            escribe(Clase::Gancho, Some(Ia::Claude), Donde::Proyecto, &sitios, "x")
                .contains("do not add it until I say yes")
        );
    }

    #[test]
    fn each_kind_is_asked_for_by_its_english_name() {
        let sitios = Sitios::de(Path::new(r"C:\casa"), Path::new(r"C:\casa\obra"));
        let first = |clase| escribe(clase, None, Donde::Proyecto, &sitios, "x").lines().next().unwrap().to_string();
        assert_eq!(
            Clase::TODAS.map(first),
            ["a skill", "a command", "an agent", "a hook", "a script"].map(|kind| format!("Make me {kind} that does this:"))
        );
    }

    #[test]
    fn todas_tienen_su_guia() {
        for ia in Ia::TODAS.into_iter().filter(|ia| ia.conversa() && *ia != Ia::KiriAgent) {
            for clase in Clase::TODAS {
                assert!(su_guia(clase, ia).starts_with("https://"));
            }
        }
        for clase in Clase::TODAS {
            assert!(su_guia(clase, Ia::KiriAgent).is_empty());
        }
    }
}
