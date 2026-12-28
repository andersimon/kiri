//! What Claude's commands and helpers do, told in plain words: Claude says it in English and for programmers. The same for
//! the English skills people download. What isn't here is shown the way Claude says it. The words are in `locales/`, under
//! `claude`; here are Claude's names and what they are recognised by.
//!
//! Taken from what version 2.1.358 says when it starts.

use std::borrow::Cow;

use rust_i18n::t;

/// The command's name, and whether something is typed after it.
const ORDENES: &[(&str, bool)] = &[
    ("advisor", true),
    ("android-widget-builder", false),
    ("auto-mode-setup", false),
    ("autocompact", true),
    ("batch", true),
    ("big-bets", true),
    ("built-in-browser", false),
    ("chrome-browser", false),
    ("claude-api", false),
    ("claude-approvals", true),
    ("clear", true),
    ("code-review", true),
    ("color", true),
    ("compact", true),
    ("computer-use", false),
    ("config", true),
    ("context", false),
    ("dataviz", false),
    ("debug", true),
    ("deep-research", false),
    ("design-sync", true),
    ("docs", false),
    ("doctor", false),
    ("docx", false),
    ("eval-builder", true),
    ("fast", true),
    ("fewer-permission-prompts", false),
    ("focus", true),
    ("goal", false),
    ("google-workspace", false),
    ("heapdump", false),
    ("import", false),
    ("import-memory", false),
    ("init", false),
    ("insights", false),
    ("iphone-widget-builder", false),
    ("list-agents", false),
    ("loop", true),
    ("mcp", true),
    ("morning", false),
    ("output-style", true),
    ("pdf", false),
    ("plugin-authoring", false),
    ("pptx", false),
    ("recap", false),
    ("reload-plugins", false),
    ("reload-skills", false),
    ("rename", true),
    ("run", false),
    ("run-skill-generator", false),
    ("schedule", false),
    ("security-review", false),
    ("simplify", true),
    ("skill-creator", false),
    ("skill-doctor", false),
    ("team-onboarding", false),
    ("ultrareview", false),
    ("update-config", false),
    ("usage", false),
    ("usage-credits", false),
    ("verify", false),
    ("workflow-authoring", false),
    ("xlsx", false),
];

/// The name, and something that tells it is Claude's own and not another with the same name.
const AYUDANTES: &[(&str, &str)] = &[
    ("claude", "catch-all"),
    ("claude-code-guide", "claude code"),
    ("explore", "read-only"),
    ("general-purpose", "general-purpose"),
    ("plan", "software architect"),
    ("statusline-setup", "status line"),
    ("web-fetch", "web pages"),
];

/// Like the helpers: the name, and something that tells it is that one and not another with the same name.
const HABILIDADES: &[(&str, &str)] = &[
    ("apple-design", "human interface guidelines"),
    ("brainstorming", "before any creative work"),
    ("design-taste-frontend", "websites, landing pages, product pages"),
    ("design-taste-frontend-v1", "original taste-skill v1"),
    ("diagnosing-superpowers", "superpowers session went wrong"),
    ("dispatching-parallel-agents", "2+ independent tasks"),
    ("executing-plans", "executing an implementation plan"),
    ("finishing-a-development-branch", "implementation is complete"),
    ("frontend-design", "distinctive, intentional visual design"),
    ("high-end-visual-design", "soft contrast, generous whitespace"),
    ("impeccable", "polish or animate a frontend"),
    ("interface-design", "craft-first interface design"),
    ("logo-design", "brand-mark design"),
    ("minimalist-ui", "warm monochrome palette"),
    ("playwright-cli", "automate browser interactions"),
    ("receiving-code-review", "receiving code review"),
    ("requesting-code-review", "verify work meets requirements"),
    ("subagent-driven-development", "plans with independent tasks"),
    ("systematic-debugging", "any bug, test failure"),
    ("test-driven-development", "before writing implementation code"),
    ("ui-ux-pro-max", "ui/ux design intelligence"),
    ("using-git-worktrees", "isolation from current workspace"),
    ("using-superpowers", "starting any conversation"),
    ("verification-before-completion", "about to claim work is complete"),
    ("writing-plans", "requirements for a multi-step task"),
    ("writing-skills", "creating new skills"),
];

fn said(key: String, locale: &str) -> String {
    t!(key, locale = locale).into_owned()
}

/// What one of its commands does and what is typed after it.
pub fn orden(nombre: &str, locale: &str) -> Option<(String, String)> {
    let nombre = nombre.rsplit(':').next().unwrap_or(nombre);
    let (nombre, pide) = ORDENES.iter().find(|una| una.0 == nombre)?;
    let asks = if *pide { said(format!("claude.command.{nombre}.asks"), locale) } else { String::new() };
    Some((said(format!("claude.command.{nombre}.does"), locale), asks))
}

pub fn habilidad(nombre: &str, detalle: &str, locale: &str) -> Option<String> {
    let nombre = la_conocida(HABILIDADES, nombre, detalle)?;
    Some(said(format!("claude.skill.{nombre}"), locale))
}

pub fn ayudante(nombre: &str, detalle: &str, locale: &str) -> Option<String> {
    let nombre = la_conocida(AYUDANTES, nombre, detalle)?;
    Some(said(format!("claude.helper.{nombre}"), locale))
}

/// What kind of helper it is, in one word. The one that does anything gets none.
pub fn clase_de_ayudante(tipo: &str) -> Cow<'_, str> {
    match tipo {
        "Explore" => t!("claude.kind.explore"),
        "Plan" => t!("claude.kind.plan"),
        "general-purpose" | "claude" => "".into(),
        otro => otro.into(),
    }
}

fn la_conocida(tabla: &[(&'static str, &str)], nombre: &str, detalle: &str) -> Option<&'static str> {
    let (nombre, detalle) = (nombre.to_lowercase(), detalle.to_lowercase());
    // Those from a plugin carry its name in front.
    let nombre = nombre.rsplit(':').next().unwrap_or(&nombre);
    tabla.iter().find(|una| una.0 == nombre && detalle.contains(una.1)).map(|una| una.0)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn keys() -> Vec<String> {
        let commands = ORDENES.iter().flat_map(|(name, asks)| {
            let asks = asks.then(|| format!("claude.command.{name}.asks"));
            [Some(format!("claude.command.{name}.does")), asks].into_iter().flatten()
        });
        let helpers = AYUDANTES.iter().map(|una| format!("claude.helper.{}", una.0));
        commands.chain(helpers).chain(HABILIDADES.iter().map(|una| format!("claude.skill.{}", una.0))).collect()
    }

    #[test]
    fn every_entry_has_its_texts_in_both_languages() {
        for locale in [crate::i18n::DEFAULT, crate::i18n::SPANISH] {
            let all = crate::_RUST_I18N_BACKEND.messages_for_locale(locale).expect("that language has a file");
            let there: std::collections::HashSet<&str> = all.iter().map(|(key, _)| key.as_ref()).collect();
            for key in keys() {
                assert!(there.contains(key.as_str()), "{locale}: {key}");
            }
            // And nothing left behind for an entry that is gone.
            let ours = keys();
            for key in there.iter().filter(|key| key.starts_with("claude.") && !key.starts_with("claude.kind.")) {
                assert!(ours.iter().any(|one| one == key), "{locale}: {key}");
            }
        }
    }

    #[test]
    fn una_orden_se_reconoce_tambien_con_su_apellido() {
        let said = Some(("Sums up the conversation to make room".to_string(), "<how to sum it up>".to_string()));
        assert_eq!(orden("compact", "en"), said);
        assert_eq!(orden("anthropic-skills:docx", "en"), orden("docx", "en"));
        assert_eq!(orden("hornea", "en"), None);
    }

    #[test]
    fn un_ayudante_que_se_llama_como_uno_de_claude_pero_es_otro_se_queda_con_lo_suyo() {
        let plan = ayudante("Plan", "Software architect agent for designing", "en");
        assert_eq!(plan.as_deref(), Some("Works out how to do something before starting"));
        assert_eq!(ayudante("Plan", "Planea las comidas de la semana", "en"), None);
    }

    #[test]
    fn una_habilidad_que_se_llama_como_otra_conocida_se_queda_con_lo_suyo() {
        let planes = habilidad("writing-plans", "Use when you have a spec or requirements for a multi-step task", "en");
        assert_eq!(planes.as_deref(), Some("Writes the plan before starting"));
        assert_eq!(habilidad("superpowers:writing-plans", "Requirements for a multi-step task", "en"), planes);
        assert_eq!(habilidad("writing-plans", "Escribe los planes del verano", "en"), None);
        assert_eq!(habilidad("nombres", "Busca nombres", "en"), None);
    }

    #[test]
    fn cada_una_esta_una_vez_y_cabe_en_un_renglon() {
        let names = [
            ORDENES.iter().map(|una| una.0).collect::<Vec<_>>(),
            AYUDANTES.iter().map(|una| una.0).collect(),
            HABILIDADES.iter().map(|una| una.0).collect(),
        ];
        for mut tabla in names {
            let all = tabla.len();
            tabla.sort();
            tabla.dedup();
            assert_eq!(tabla.len(), all);
        }
        for locale in [crate::i18n::DEFAULT, crate::i18n::SPANISH] {
            for key in keys().into_iter().filter(|key| !key.ends_with(".asks")) {
                let detalle = said(key.clone(), locale);
                assert!(detalle.chars().count() <= 70 && !detalle.ends_with('.'), "{locale} {key}: {detalle}");
            }
        }
    }
}
