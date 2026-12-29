//! Los proveedores más usados, con lo que hay que saber de cada uno. Todo comprobado en su documentación el 27 de
//! diciembre de 2026: si algo cambia allí, se cambia aquí con su fecha.

/// Cómo se sabe si una clave vale sin gastar nada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comprueba {
    /// Su lista de modelos ya la pide.
    ConLaLista,
    /// La lista es pública, pero aquí sí la pide.
    En(&'static str),
    /// Mandándole una petición sin nada dentro: la rechaza antes de llegar a ningún modelo, y por qué la rechaza dice si
    /// la clave vale.
    ConUnaVacia,
    /// No lleva clave.
    NoHaceFalta,
}

/// Cómo se le dice a Claude Code o a Codex que vayan con él.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Suya {
    /// Vacía: la que ya usa el programa.
    pub direccion: &'static str,
    /// El que lleva si no se elige otro. Vacío: el de siempre del programa.
    pub modelo: &'static str,
    /// Para lo pequeño que hace por detrás. Vacío: el mismo.
    pub rapido: &'static str,
}

/// Qué hace con lo que se le manda, según él mismo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Datos {
    /// A key in `locales/`, like `cuando` and `Conocido::para`.
    pub dice: &'static str,
    /// La página donde lo dice.
    pub donde: &'static str,
    /// Si no la fecha la propia página, cuándo se leyó.
    pub cuando: &'static str,
}

pub struct Conocido {
    /// Como lo llaman models.dev y OpenCode.
    pub id: &'static str,
    pub nombre: &'static str,
    pub para: &'static str,
    /// Donde OpenCode busca su clave.
    pub variable: &'static str,
    /// La compatible con OpenAI.
    pub direccion: &'static str,
    /// La página donde se saca la clave.
    pub saca: &'static str,
    pub comprueba: Comprueba,
    pub claude: Option<Suya>,
    pub codex: Option<Suya>,
    pub datos: Option<Datos>,
}

const LEIDO: &str = "providers.read_dec_27";

const fn suya(direccion: &'static str, modelo: &'static str, rapido: &'static str) -> Option<Suya> {
    Some(Suya { direccion, modelo, rapido })
}

const fn dice(dice: &'static str, donde: &'static str, cuando: &'static str) -> Option<Datos> {
    Some(Datos { dice, donde, cuando })
}

/// La lista corta, en el orden en que sale. Claude Code y Codex, solo con los que explican ellos mismos cómo se hace.
pub static CONOCIDOS: [Conocido; 16] = [
    Conocido {
        id: "openrouter",
        nombre: "OpenRouter",
        para: "providers.for_openrouter",
        variable: "OPENROUTER_API_KEY",
        direccion: "https://openrouter.ai/api/v1",
        saca: "https://openrouter.ai/settings/keys",
        comprueba: Comprueba::En("https://openrouter.ai/api/v1/key"),
        claude: suya("https://openrouter.ai/api", "~anthropic/claude-sonnet-latest", "~anthropic/claude-haiku-latest"),
        codex: suya("https://openrouter.ai/api/v1", "~openai/gpt-sol-latest", ""),
        datos: dice(
            "providers.keeps_openrouter",
            "https://openrouter.ai/docs/guides/privacy/data-collection",
            LEIDO,
        ),
    },
    Conocido {
        id: "vercel",
        nombre: "Vercel AI Gateway",
        para: "providers.for_vercel",
        variable: "AI_GATEWAY_API_KEY",
        direccion: "https://ai-gateway.vercel.sh/v1",
        saca: "https://vercel.com/d?to=%2F%5Bteam%5D%2F%7E%2Fai-gateway%2Fapi-keys",
        comprueba: Comprueba::En("https://ai-gateway.vercel.sh/v1/credits"),
        claude: suya("https://ai-gateway.vercel.sh/claude-code", "anthropic/claude-sonnet-5.6", "anthropic/claude-haiku-5.5"),
        codex: suya("https://ai-gateway.vercel.sh/codex/v1", "openai/gpt-6.3-astra", ""),
        datos: dice(
            "providers.keeps_vercel",
            "https://vercel.com/docs/ai-gateway/security-and-compliance/zdr",
            "providers.dated_dec_17",
        ),
    },
    Conocido {
        id: "nearai",
        nombre: "NEAR AI",
        para: "providers.for_nearai",
        variable: "NEARAI_API_KEY",
        direccion: "https://cloud-api.near.ai/v1",
        saca: "https://cloud.near.ai",
        comprueba: Comprueba::ConUnaVacia,
        claude: suya("https://cloud-api.near.ai", "anthropic/claude-sonnet-5-6", "anthropic/claude-haiku-5-5"),
        codex: suya("https://cloud-api.near.ai/v1", "z-ai/glm-5.3-flash", ""),
        datos: dice(
            "providers.keeps_nearai",
            "https://docs.near.ai/cloud/models",
            LEIDO,
        ),
    },
    Conocido {
        id: "anthropic",
        nombre: "Anthropic",
        para: "providers.for_anthropic",
        variable: "ANTHROPIC_API_KEY",
        direccion: "https://api.anthropic.com/v1",
        saca: "https://platform.claude.com/settings/keys",
        comprueba: Comprueba::ConLaLista,
        claude: suya("", "", ""),
        codex: None,
        datos: dice(
            "providers.keeps_anthropic",
            "https://privacy.claude.com/en/articles/7996866-how-long-do-you-store-my-organization-s-data",
            "providers.dated_jul_1",
        ),
    },
    Conocido {
        id: "openai",
        nombre: "OpenAI",
        para: "providers.for_openai",
        variable: "OPENAI_API_KEY",
        direccion: "https://api.openai.com/v1",
        saca: "https://platform.openai.com/api-keys",
        comprueba: Comprueba::ConLaLista,
        claude: None,
        codex: suya("https://api.openai.com/v1", "", ""),
        datos: dice(
            "providers.keeps_openai",
            "https://developers.openai.com/api/docs/guides/your-data",
            LEIDO,
        ),
    },
    Conocido {
        id: "google",
        nombre: "Google",
        para: "providers.for_google",
        variable: "GOOGLE_GENERATIVE_AI_API_KEY",
        direccion: "https://generativelanguage.googleapis.com/v1beta/openai",
        saca: "https://aistudio.google.com/api-keys",
        comprueba: Comprueba::ConLaLista,
        claude: None,
        codex: None,
        datos: dice(
            "providers.keeps_google",
            "https://aistudio.google.com/docs/terms",
            "providers.dated_mar_23",
        ),
    },
    Conocido {
        id: "xai",
        nombre: "xAI",
        para: "providers.for_xai",
        variable: "XAI_API_KEY",
        direccion: "https://api.x.ai/v1",
        saca: "https://console.x.ai",
        comprueba: Comprueba::ConLaLista,
        claude: None,
        codex: None,
        datos: dice(
            "providers.keeps_xai",
            "https://docs.grok.com/developers/faq/security",
            LEIDO,
        ),
    },
    Conocido {
        id: "deepseek",
        nombre: "DeepSeek",
        para: "providers.for_deepseek",
        variable: "DEEPSEEK_API_KEY",
        direccion: "https://api.deepseek.com",
        saca: "https://platform.deepseek.com/api_keys",
        comprueba: Comprueba::ConLaLista,
        claude: suya("https://api.deepseek.com/anthropic", "deepseek-flash[1m]", "deepseek-flash"),
        codex: suya("https://api.deepseek.com", "deepseek-flash", ""),
        datos: dice(
            "providers.keeps_deepseek",
            "https://cdn.deepseek.com/policies/en-US/deepseek-privacy-policy.html",
            "providers.dated_feb_10",
        ),
    },
    Conocido {
        id: "alibaba",
        nombre: "Alibaba (Qwen)",
        para: "providers.for_alibaba",
        variable: "DASHSCOPE_API_KEY",
        direccion: "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
        saca: "https://www.alibabacloud.com/help/en/model-studio/get-api-key",
        comprueba: Comprueba::ConLaLista,
        claude: suya("https://dashscope-intl.aliyuncs.com/apps/anthropic", "qwen3.7-max", "qwen3.6-flash"),
        codex: suya("https://dashscope-intl.aliyuncs.com/compatible-mode/v1", "qwen3.7-max", ""),
        datos: dice(
            "providers.keeps_alibaba",
            "https://www.alibabacloud.com/help/en/model-studio/privacy-notice",
            "providers.dated_oct_11",
        ),
    },
    Conocido {
        id: "zai",
        nombre: "Z.ai",
        para: "providers.for_zai",
        variable: "ZHIPU_API_KEY",
        direccion: "https://api.z.ai/api/paas/v4",
        saca: "https://z.ai/manage-apikey/apikey-list",
        comprueba: Comprueba::ConLaLista,
        claude: suya("https://api.z.ai/api/anthropic", "glm-5.4[1m]", "glm-5.3-flash[1m]"),
        codex: suya("https://api.z.ai/api/v1", "glm-5.4", ""),
        datos: dice(
            "providers.keeps_zai",
            "https://docs.z.ai/legal-agreement/privacy-policy",
            "providers.dated_dec_5",
        ),
    },
    Conocido {
        id: "moonshotai",
        nombre: "Moonshot (Kimi)",
        para: "providers.for_moonshot",
        variable: "MOONSHOT_API_KEY",
        direccion: "https://api.moonshot.ai/v1",
        saca: "https://platform.kimi.ai/console/api-keys",
        comprueba: Comprueba::ConLaLista,
        claude: suya("https://api.moonshot.ai/anthropic", "kimi-k3[1m]", ""),
        codex: suya("https://api.moonshot.ai/v1", "kimi-k3.1-pro", ""),
        // Su política no dice qué hace con lo que llega por aquí.
        datos: None,
    },
    Conocido {
        id: "mistral",
        nombre: "Mistral",
        para: "providers.for_mistral",
        variable: "MISTRAL_API_KEY",
        direccion: "https://api.mistral.ai/v1",
        saca: "https://console.mistral.ai/api-keys",
        comprueba: Comprueba::ConLaLista,
        claude: None,
        codex: None,
        datos: dice(
            "providers.keeps_mistral",
            "https://help.mistral.ai/en/articles/347617-do-you-use-my-user-data-to-train-your-artificial-intelligence-models",
            LEIDO,
        ),
    },
    Conocido {
        id: "groq",
        nombre: "Groq",
        para: "providers.for_groq",
        variable: "GROQ_API_KEY",
        direccion: "https://api.groq.com/openai/v1",
        saca: "https://console.groq.com/keys",
        comprueba: Comprueba::ConLaLista,
        claude: None,
        codex: None,
        datos: dice(
            "providers.keeps_groq",
            "https://console.groq.com/docs/your-data",
            LEIDO,
        ),
    },
    Conocido {
        id: "togetherai",
        nombre: "Together AI",
        para: "providers.for_together",
        variable: "TOGETHER_API_KEY",
        direccion: "https://api.together.ai/v1",
        saca: "https://api.together.ai/settings/api-keys",
        comprueba: Comprueba::ConLaLista,
        claude: None,
        codex: None,
        datos: dice(
            "providers.keeps_together",
            "https://docs.together.ai/docs/administration/privacy",
            LEIDO,
        ),
    },
    Conocido {
        id: "fireworks-ai",
        nombre: "Fireworks AI",
        para: "providers.for_fireworks",
        variable: "FIREWORKS_API_KEY",
        direccion: "https://api.fireworks.ai/inference/v1",
        saca: "https://app.fireworks.ai/settings/users/api-keys",
        comprueba: Comprueba::ConLaLista,
        claude: suya("https://api.fireworks.ai/inference", "glm-latest", ""),
        codex: suya("https://api.fireworks.ai/inference/v1", "glm-latest", ""),
        datos: dice(
            "providers.keeps_fireworks",
            "https://docs.fireworks.ai/guides/security_compliance/data_handling",
            LEIDO,
        ),
    },
    Conocido {
        id: "ollama",
        nombre: "Ollama, en tu ordenador",
        para: "providers.for_ollama",
        variable: "",
        direccion: "http://127.0.0.1:11434/v1",
        saca: "https://ollama.com/download",
        comprueba: Comprueba::NoHaceFalta,
        claude: suya("http://127.0.0.1:11434", "", ""),
        codex: suya("http://127.0.0.1:11434/v1", "", ""),
        datos: None,
    },
];

pub fn conocido(id: &str) -> Option<&'static Conocido> {
    CONOCIDOS.iter().find(|uno| uno.id == id)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::claves::direccion::Direccion;

    #[test]
    fn a_todos_se_les_puede_llamar_y_no_hay_dos_iguales() {
        for (n, uno) in CONOCIDOS.iter().enumerate() {
            let suyas = [uno.claude, uno.codex].into_iter().flatten().map(|suya| suya.direccion).filter(|una| !una.is_empty());
            for direccion in suyas.chain([uno.direccion, uno.saca]) {
                assert!(Direccion::de(direccion).is_ok(), "{}: {direccion}", uno.id);
            }
            assert!(CONOCIDOS[n + 1..].iter().all(|otro| otro.id != uno.id && (otro.variable != uno.variable)), "{}", uno.id);
        }
    }

    #[test]
    fn lo_que_se_dice_de_cada_uno_cabe_y_lleva_su_fuente() {
        for locale in [crate::i18n::DEFAULT, crate::i18n::SPANISH] {
            // A key that is in no file comes back as it is, with the language in front.
            let said = |key: &str| {
                let text = rust_i18n::t!(key, locale = locale).into_owned();
                assert!(!text.ends_with(key), "no text for {key} in {locale}");
                text
            };
            for uno in &CONOCIDOS {
                let para = said(uno.para);
                assert!(para.chars().count() <= 75, "{}: {para}", uno.id);
                let Some(datos) = uno.datos else { continue };
                let dice = said(datos.dice);
                assert!(dice.ends_with('.') && dice.chars().count() <= 140, "{}: {dice}", uno.id);
                assert!(datos.donde.starts_with("https://") && said(datos.cuando).contains("2026"), "{}", uno.id);
            }
        }
    }

    #[test]
    fn solo_uno_no_lleva_clave() {
        let sin: Vec<_> = CONOCIDOS.iter().filter(|uno| uno.comprueba == Comprueba::NoHaceFalta).map(|uno| uno.id).collect();
        assert_eq!(sin, ["ollama"]);
        assert!(CONOCIDOS.iter().all(|uno| uno.variable.is_empty() == (uno.id == "ollama")));
    }
}
