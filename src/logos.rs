//! El logo de quien hace cada modelo, en una sola tinta. También el de los servicios que los sirven, para los nombres
//! de los grupos. Es la única excepción a los colores de kiri: cada uno lleva el de su marca, apagado, y las que son en
//! blanco y negro, el del texto de al lado. Los colores, como todos, en `tema.rs`.
//!
//! Las marcas son de sus dueños: aquí solo sirven para nombrarlas. De dónde salen los dibujos, en `THIRD-PARTY.md`.

use gpui_kit::*;

use crate::ias::Ia;

/// El orden es el de la lista de marcas: primero las que más se usan, los servicios detrás y lo desconocido al final.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Casa {
    Anthropic,
    OpenAi,
    Google,
    Xai,
    DeepSeek,
    Alibaba,
    Moonshot,
    Zai,
    Mistral,
    Meta,
    MiniMax,
    Xiaomi,
    Nvidia,
    Microsoft,
    Cohere,
    Perplexity,
    Amazon,
    ByteDance,
    Tencent,
    Baidu,
    StepFun,
    Nous,
    GitHub,
    OpenCode,
    OpenRouter,
    Ollama,
    Groq,
    Cerebras,
    HuggingFace,
    Together,
    Fireworks,
    Vercel,
    LmStudio,
    /// No se sabe de quién es: un dibujo propio, y sin nombre.
    Otra,
}

/// Por cómo se llaman sus modelos. Se mira entero o el principio de cada palabra: «o3» no puede salir de «demo3».
/// Manda el primero que casa: un Nemotron o un Hermes hechos a partir de un Llama son de quien los ha hecho.
const MODELOS: [(&str, Casa); 45] = [
    ("nemotron", Casa::Nvidia),
    ("hermes", Casa::Nous),
    ("nousresearch", Casa::Nous),
    ("sonar", Casa::Perplexity),
    ("deepseek", Casa::DeepSeek),
    ("claude", Casa::Anthropic),
    ("opus", Casa::Anthropic),
    ("sonnet", Casa::Anthropic),
    ("haiku", Casa::Anthropic),
    ("fable", Casa::Anthropic),
    ("gpt", Casa::OpenAi),
    ("codex", Casa::OpenAi),
    ("o1", Casa::OpenAi),
    ("o3", Casa::OpenAi),
    ("o4", Casa::OpenAi),
    ("gemini", Casa::Google),
    ("gemma", Casa::Google),
    ("grok", Casa::Xai),
    ("qwen", Casa::Alibaba),
    ("kimi", Casa::Moonshot),
    ("moonshot", Casa::Moonshot),
    ("glm", Casa::Zai),
    ("chatglm", Casa::Zai),
    ("mistral", Casa::Mistral),
    ("ministral", Casa::Mistral),
    ("mixtral", Casa::Mistral),
    ("pixtral", Casa::Mistral),
    ("codestral", Casa::Mistral),
    ("devstral", Casa::Mistral),
    ("magistral", Casa::Mistral),
    ("minimax", Casa::MiniMax),
    ("mimo", Casa::Xiaomi),
    ("phi", Casa::Microsoft),
    ("command", Casa::Cohere),
    ("cohere", Casa::Cohere),
    ("nova", Casa::Amazon),
    ("doubao", Casa::ByteDance),
    ("seed", Casa::ByteDance),
    ("hunyuan", Casa::Tencent),
    ("ernie", Casa::Baidu),
    ("step", Casa::StepFun),
    ("stepfun", Casa::StepFun),
    ("llama", Casa::Meta),
    ("xiaomi", Casa::Xiaomi),
    ("tencent", Casa::Tencent),
];

/// Estas son también palabras corrientes, o el principio de otras: solo valen enteras, con su número detrás o sin él.
const ENTERAS: [&str; 6] = ["phi", "command", "nova", "seed", "step", "mimo"];

/// Cómo empieza el nombre de quien da modelos o de su programa, sin espacios ni signos.
const NOMBRES: [(&str, Casa); 43] = [
    ("anthropic", Casa::Anthropic),
    ("claude", Casa::Anthropic),
    ("openai", Casa::OpenAi),
    ("codex", Casa::OpenAi),
    ("google", Casa::Google),
    ("antigravity", Casa::Google),
    ("gemini", Casa::Google),
    ("xai", Casa::Xai),
    ("grok", Casa::Xai),
    ("deepseek", Casa::DeepSeek),
    ("alibaba", Casa::Alibaba),
    ("qwen", Casa::Alibaba),
    ("moonshot", Casa::Moonshot),
    ("kimi", Casa::Moonshot),
    ("zai", Casa::Zai),
    ("zhipu", Casa::Zai),
    ("mistral", Casa::Mistral),
    ("meta", Casa::Meta),
    ("minimax", Casa::MiniMax),
    ("xiaomi", Casa::Xiaomi),
    ("nvidia", Casa::Nvidia),
    ("microsoft", Casa::Microsoft),
    ("azure", Casa::Microsoft),
    ("cohere", Casa::Cohere),
    ("perplexity", Casa::Perplexity),
    ("amazon", Casa::Amazon),
    ("bytedance", Casa::ByteDance),
    ("tencent", Casa::Tencent),
    ("baidu", Casa::Baidu),
    ("stepfun", Casa::StepFun),
    ("nous", Casa::Nous),
    ("github", Casa::GitHub),
    ("copilot", Casa::GitHub),
    ("opencode", Casa::OpenCode),
    ("openrouter", Casa::OpenRouter),
    ("ollama", Casa::Ollama),
    ("groq", Casa::Groq),
    ("cerebras", Casa::Cerebras),
    ("huggingface", Casa::HuggingFace),
    ("together", Casa::Together),
    ("fireworks", Casa::Fireworks),
    ("vercel", Casa::Vercel),
    ("lmstudio", Casa::LmStudio),
];

impl Casa {
    /// La dueña del modelo: Copilot y OpenCode llevan los de otros, y entonces manda el modelo.
    pub fn de(ia: Ia, modelo: Option<&str>) -> Self {
        modelo.and_then(Self::del_modelo).unwrap_or(match ia {
            Ia::Claude => Self::Anthropic,
            Ia::Codex => Self::OpenAi,
            Ia::Antigravity | Ia::Gemini => Self::Google,
            // De un modelo que no se conoce no se dice que sea de quien lo sirve.
            _ if modelo.is_some_and(|modelo| !modelo.is_empty()) && matches!(ia, Ia::Copilot | Ia::OpenCode) => Self::Otra,
            Ia::Copilot => Self::GitHub,
            Ia::OpenCode => Self::OpenCode,
            Ia::KiriAgent => Self::Otra,
            Ia::Grok => Self::Xai,
            Ia::Terminal => Self::Otra,
        })
    }

    /// La de un renglón de una lista: por cómo se pide el modelo o, si no, por cómo se llama. Con la clave de otro, de
    /// uno que no se conoce no se dice que sea de la IA que lo lleva.
    pub fn de_un_renglon(ia: Ia, modelo: Option<&str>, nombre: &str, con_la_clave_de_otro: bool) -> Self {
        let por_su_nombre = || Self::del_modelo(nombre);
        modelo.and_then(Self::del_modelo).or_else(por_su_nombre).unwrap_or_else(|| {
            if con_la_clave_de_otro && modelo.is_some() { Self::Otra } else { Self::de(ia, modelo) }
        })
    }

    pub fn del_modelo(modelo: &str) -> Option<Self> {
        let modelo = modelo.to_lowercase();
        let palabras: Vec<&str> = modelo.split(|letra: char| !letra.is_alphanumeric()).collect();
        let es = |palabra: &str, nombre: &str| match palabra.strip_prefix(nombre) {
            Some("") => true,
            Some(detras) if ENTERAS.contains(&nombre) => detras.bytes().all(|b| b.is_ascii_digit()),
            Some(_) => nombre.len() > 2,
            None => false,
        };
        MODELOS.iter().find(|(nombre, _)| palabras.iter().any(|palabra| es(palabra, nombre))).map(|(_, casa)| *casa)
    }

    /// La de un grupo o un proveedor, por cómo se llama: «OpenRouter», «Alibaba (Qwen)», «GitHub Copilot».
    pub fn de_nombre(nombre: &str) -> Option<Self> {
        let llano: String = nombre.to_lowercase().chars().filter(|letra| letra.is_alphanumeric()).collect();
        NOMBRES.iter().find(|(empieza, _)| llano.starts_with(empieza)).map(|(_, casa)| *casa)
    }

    /// Cómo se llama la empresa, si se sabe.
    pub fn nombre(self) -> Option<&'static str> {
        Some(match self {
            Self::Anthropic => "Anthropic",
            Self::OpenAi => "OpenAI",
            Self::Google => "Google",
            Self::Xai => "xAI",
            Self::DeepSeek => "DeepSeek",
            Self::Alibaba => "Alibaba",
            Self::Moonshot => "Moonshot",
            Self::Zai => "Z.ai",
            Self::Mistral => "Mistral",
            Self::Meta => "Meta",
            Self::MiniMax => "MiniMax",
            Self::Xiaomi => "Xiaomi",
            Self::Nvidia => "NVIDIA",
            Self::Microsoft => "Microsoft",
            Self::Cohere => "Cohere",
            Self::Perplexity => "Perplexity",
            Self::Amazon => "Amazon",
            Self::ByteDance => "ByteDance",
            Self::Tencent => "Tencent",
            Self::Baidu => "Baidu",
            Self::StepFun => "StepFun",
            Self::Nous => "Nous Research",
            Self::GitHub => "GitHub",
            Self::OpenCode => "OpenCode",
            Self::OpenRouter => "OpenRouter",
            Self::Ollama => "Ollama",
            Self::Groq => "Groq",
            Self::Cerebras => "Cerebras",
            Self::HuggingFace => "Hugging Face",
            Self::Together => "Together AI",
            Self::Fireworks => "Fireworks AI",
            Self::Vercel => "Vercel",
            Self::LmStudio => "LM Studio",
            Self::Otra => return None,
        })
    }

    fn dibujo(self) -> &'static [u8] {
        match self {
            Self::Anthropic => include_bytes!("../recursos/logos/claude.svg"),
            Self::OpenAi => include_bytes!("../recursos/logos/openai.svg"),
            Self::Google => include_bytes!("../recursos/logos/gemini.svg"),
            Self::Xai => include_bytes!("../recursos/logos/grok.svg"),
            Self::DeepSeek => include_bytes!("../recursos/logos/deepseek.svg"),
            Self::Alibaba => include_bytes!("../recursos/logos/qwen.svg"),
            Self::Moonshot => include_bytes!("../recursos/logos/kimi.svg"),
            Self::Zai => include_bytes!("../recursos/logos/zai.svg"),
            Self::Mistral => include_bytes!("../recursos/logos/mistral.svg"),
            Self::Meta => include_bytes!("../recursos/logos/meta.svg"),
            Self::MiniMax => include_bytes!("../recursos/logos/minimax.svg"),
            Self::Xiaomi => include_bytes!("../recursos/logos/xiaomimimo.svg"),
            Self::Nvidia => include_bytes!("../recursos/logos/nvidia.svg"),
            Self::Microsoft => include_bytes!("../recursos/logos/microsoft.svg"),
            Self::Cohere => include_bytes!("../recursos/logos/cohere.svg"),
            Self::Perplexity => include_bytes!("../recursos/logos/perplexity.svg"),
            Self::Amazon => include_bytes!("../recursos/logos/nova.svg"),
            Self::ByteDance => include_bytes!("../recursos/logos/bytedance.svg"),
            Self::Tencent => include_bytes!("../recursos/logos/tencent.svg"),
            Self::Baidu => include_bytes!("../recursos/logos/baidu.svg"),
            Self::StepFun => include_bytes!("../recursos/logos/stepfun.svg"),
            Self::Nous => include_bytes!("../recursos/logos/nousresearch.svg"),
            Self::GitHub => include_bytes!("../recursos/logos/githubcopilot.svg"),
            Self::OpenCode => include_bytes!("../recursos/logos/opencode.svg"),
            Self::OpenRouter => include_bytes!("../recursos/logos/openrouter.svg"),
            Self::Ollama => include_bytes!("../recursos/logos/ollama.svg"),
            Self::Groq => include_bytes!("../recursos/logos/groq.svg"),
            Self::Cerebras => include_bytes!("../recursos/logos/cerebras.svg"),
            Self::HuggingFace => include_bytes!("../recursos/logos/huggingface.svg"),
            Self::Together => include_bytes!("../recursos/logos/together.svg"),
            Self::Fireworks => include_bytes!("../recursos/logos/fireworks.svg"),
            Self::Vercel => include_bytes!("../recursos/logos/vercel.svg"),
            Self::LmStudio => include_bytes!("../recursos/logos/lmstudio.svg"),
            Self::Otra => include_bytes!("../recursos/logos/otra.svg"),
        }
    }

    pub fn logo(self, lado: f32, color: Hsla) -> Svg {
        svg().data(self.dibujo()).size(px(lado)).flex_none().text_color(color)
    }
}

/// Todas, en su orden, para las pruebas.
#[cfg(test)]
pub(crate) const TODAS: [Casa; 34] = [
    Casa::Anthropic, Casa::OpenAi, Casa::Google, Casa::Xai, Casa::DeepSeek, Casa::Alibaba, Casa::Moonshot, Casa::Zai,
    Casa::Mistral, Casa::Meta, Casa::MiniMax, Casa::Xiaomi, Casa::Nvidia, Casa::Microsoft, Casa::Cohere,
    Casa::Perplexity, Casa::Amazon, Casa::ByteDance, Casa::Tencent, Casa::Baidu, Casa::StepFun, Casa::Nous,
    Casa::GitHub, Casa::OpenCode, Casa::OpenRouter, Casa::Ollama, Casa::Groq, Casa::Cerebras, Casa::HuggingFace,
    Casa::Together, Casa::Fireworks, Casa::Vercel, Casa::LmStudio, Casa::Otra,
];

#[cfg(test)]
mod pruebas {
    use super::{Casa, TODAS};
    use crate::ias::Ia;

    #[test]
    fn cada_modelo_lleva_el_logo_de_quien_lo_hace() {
        for (modelo, casa) in [
            ("claude-opus-5-6", Casa::Anthropic),
            ("Sonnet 5.6", Casa::Anthropic),
            ("anthropic/claude-haiku-5-5", Casa::Anthropic),
            ("gpt-5.5-codex", Casa::OpenAi),
            ("o3", Casa::OpenAi),
            ("gemini-3-pro", Casa::Google),
            ("openrouter/google/gemini-3.5-flash", Casa::Google),
            ("xai/grok-5", Casa::Xai),
            ("qwen3-coder", Casa::Alibaba),
            ("deepseek/deepseek-flash", Casa::DeepSeek),
            ("deepseek-r1-distill-llama-70b", Casa::DeepSeek),
            ("kimi-k3[1m]", Casa::Moonshot),
            ("moonshotai/k2", Casa::Moonshot),
            ("z-ai/glm-5.4", Casa::Zai),
            ("mistralai/mistral-small-4", Casa::Mistral),
            ("codestral-25", Casa::Mistral),
            ("devstral", Casa::Mistral),
            ("magistral-medium", Casa::Mistral),
            ("llama-5", Casa::Meta),
            ("meta/llama3.3:70b", Casa::Meta),
            ("MiniMax-M2", Casa::MiniMax),
            ("mimo-v2-pro", Casa::Xiaomi),
            ("nvidia/llama-3.1-nemotron-70b", Casa::Nvidia),
            ("phi4:14b", Casa::Microsoft),
            ("Phi-4 mini", Casa::Microsoft),
            ("command-r-plus", Casa::Cohere),
            ("sonar-pro", Casa::Perplexity),
            ("amazon/nova-pro", Casa::Amazon),
            ("doubao-1.6", Casa::ByteDance),
            ("seed-oss-36b", Casa::ByteDance),
            ("hunyuan-a13b", Casa::Tencent),
            ("ernie-4.5", Casa::Baidu),
            ("step-3.5-flash", Casa::StepFun),
            ("nousresearch/hermes-4-405b", Casa::Nous),
        ] {
            assert_eq!(Casa::del_modelo(modelo), Some(casa), "{modelo}");
        }
        // «step», «command», «seed», «nova» y «phi» solo valen enteras.
        for otro in ["demo3", "big-pickle", "", "stepper-1", "commander", "seedling", "novato-2", "philo", "mimosa"] {
            assert_eq!(Casa::del_modelo(otro), None, "{otro}");
        }
    }

    #[test]
    fn grok_de_xai_no_es_groq() {
        assert_eq!(Casa::del_modelo("grok-5-fast"), Some(Casa::Xai));
        assert_eq!(Casa::del_modelo("groq/compound"), None);
        assert_eq!((Casa::de_nombre("Groq"), Casa::de_nombre("Grok")), (Some(Casa::Groq), Some(Casa::Xai)));
    }

    #[test]
    fn de_un_grupo_o_un_proveedor_sale_el_logo_por_su_nombre() {
        for casa in TODAS {
            if let Some(nombre) = casa.nombre() {
                assert_eq!(Casa::de_nombre(nombre), Some(casa), "{nombre}");
            }
        }
        for (nombre, casa) in [
            ("Alibaba (Qwen)", Casa::Alibaba),
            ("Moonshot (Kimi)", Casa::Moonshot),
            ("GitHub Copilot", Casa::GitHub),
            ("OpenCode Zen", Casa::OpenCode),
            ("Ollama, en tu ordenador", Casa::Ollama),
            ("Vercel AI Gateway", Casa::Vercel),
            ("z-ai", Casa::Zai),
        ] {
            assert_eq!(Casa::de_nombre(nombre), Some(casa), "{nombre}");
        }
        for otro in ["En tu ordenador", "NEAR AI", "Con qué se paga Claude", "Si no está", "Programas", "Se pueden conectar", ""] {
            assert_eq!(Casa::de_nombre(otro), None, "{otro}");
        }
    }

    #[test]
    fn si_no_se_sabe_el_modelo_sale_el_de_la_ia_y_si_es_de_otro_no_se_inventa() {
        assert_eq!(Casa::de(Ia::Claude, None), Casa::Anthropic);
        assert_eq!(Casa::de(Ia::Copilot, None), Casa::GitHub);
        assert_eq!(Casa::de(Ia::Copilot, Some("claude-sonnet-5.6")), Casa::Anthropic);
        assert_eq!(Casa::de(Ia::OpenCode, Some("opencode/big-pickle")), Casa::Otra);
        assert_eq!((Casa::Otra.nombre(), Casa::Xai.nombre()), (None, Some("xAI")));
        // En una lista también vale cómo se llama, y con la clave de otro lo desconocido no es de la IA.
        assert_eq!(Casa::de_un_renglon(Ia::OpenCode, Some("x/abc"), "DeepSeek V4.1", false), Casa::DeepSeek);
        assert_eq!(Casa::de_un_renglon(Ia::Claude, Some("otros/modelo-1"), "Otros: Modelo 1", true), Casa::Otra);
        assert_eq!(Casa::de_un_renglon(Ia::Claude, Some("claude-x"), "X", false), Casa::Anthropic);
        assert_eq!(Casa::de_un_renglon(Ia::Claude, None, "Claude, el de siempre", true), Casa::Anthropic);
    }

    #[test]
    fn los_dibujos_son_solo_un_trazo_y_no_piden_nada_de_fuera() {
        assert!(TODAS.is_sorted());
        for casa in TODAS {
            let dibujo = std::str::from_utf8(casa.dibujo()).unwrap();
            assert!(dibujo.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\""), "{casa:?}");
            assert!(!["href", "<image", "<style", "<script", "url("].iter().any(|raro| dibujo.contains(raro)), "{casa:?}");
        }
    }
}
