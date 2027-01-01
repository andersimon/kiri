//! Con quién hace kiri lo suyo: el Claude de la persona o un modelo de un proveedor que ha puesto con su clave.

use std::path::PathBuf;

use gpui_kit::App;
use rust_i18n::t;

use super::{Ayuda, LOS_DE_SIEMPRE, recado};
use crate::claves::{self, Claves, Contestado, Elegido, dollars, shown_name};
use crate::cuentas::{Cuentas, Situacion};
use crate::guardado;
use crate::ias::{Ia, Instaladas};
use crate::modelos;

/// Lo que hace falta para preguntarle, sin la clave: esa se lee de Windows justo al usarla.
#[derive(Debug, Clone)]
pub enum Quien {
    Claude { programa: PathBuf, modelo: String },
    Otro(Box<Elegido>),
    OpenCode { programa: PathBuf, modelo: String },
}

impl Quien {
    /// Tarda: nunca en el hilo de la ventana. `quick` asks Claude to answer without thinking it over.
    pub(super) fn manda(&self, encargo: &str, dice: &str, quick: bool) -> Result<Contestado, String> {
        match self {
            Self::Claude { programa, modelo } => {
                recado::manda(programa, &guardado::sitio().join("recados"), modelo, encargo, dice, quick)
            }
            Self::Otro(elegido) => claves::pregunta(elegido, encargo, dice),
            Self::OpenCode { programa, modelo } => {
                recado::manda_opencode(programa, &guardado::sitio().join("recados"), modelo, encargo, dice)
            }
        }
    }
}

impl Ayuda {
    /// With whom it would go now. If what was chosen is gone, it is not swapped silently: no one who has not been
    /// told reads the chats, and nothing is spent where it was not expected. Without Claude signed in, an OpenCode
    /// model (Vercel AI Gateway Token Pass first) can title the chats instead of asking for an Anthropic key.
    pub fn quien(cx: &App) -> Result<Quien, String> {
        let ayuda = Self::puesta(cx);
        if let Some(modelo) = ayuda.opencode.clone() {
            let opencode = Instaladas::de(Ia::OpenCode, cx).ok_or_else(|| t!("helper.needs_opencode").into_owned())?;
            return Ok(Quien::OpenCode { programa: opencode.programa, modelo });
        }
        if let Some(elegido) = ayuda.con {
            let nombre = shown_name(&elegido.proveedor.nombre);
            let puesto = Claves::de(&elegido.proveedor.id, cx).filter(|puesto| puesto.listo());
            let puesto = puesto.ok_or_else(|| t!("helper.key_gone", name = nombre).into_owned())?;
            // Si ha cambiado de precio desde que se eligió, vale el de ahora.
            let modelo = puesto.modelos.iter().find(|uno| uno.id == elegido.modelo.id).cloned().unwrap_or(elegido.modelo);
            return Ok(Quien::Otro(Box::new(Elegido { proveedor: puesto.proveedor.clone(), modelo })));
        }
        let claude = Instaladas::de(Ia::Claude, cx);
        let claude_ready = claude.is_some() && Cuentas::como_esta(Ia::Claude, cx) == Situacion::Lista;
        if !claude_ready
            && let Some(opencode) = Instaladas::de(Ia::OpenCode, cx)
        {
            return Ok(Quien::OpenCode { programa: opencode.programa, modelo: claves::TOKEN_PASS_HELPER.to_string() });
        }
        let claude = claude.ok_or_else(|| t!("helper.needs_claude").into_owned())?;
        Ok(Quien::Claude { programa: claude.programa, modelo: ayuda.modelo })
    }

    pub fn se_puede(cx: &App) -> bool {
        let ayuda = Self::puesta(cx);
        if ayuda.con.is_some() || ayuda.opencode.is_some() {
            return Self::quien(cx).is_ok();
        }
        if Cuentas::como_esta(Ia::Claude, cx) == Situacion::Lista && Instaladas::de(Ia::Claude, cx).is_some() {
            return true;
        }
        Instaladas::de(Ia::OpenCode, cx).is_some()
    }

    /// Lo que se hace sin que nadie esté mirando también dice por qué no ha salido, pero una vez.
    pub fn no_ha_podido(porque: String, cx: &mut App) {
        if Self::puesta(cx).fallo.as_ref() != Some(&porque) {
            Self::cambia(cx, |ayuda| ayuda.fallo = Some(porque));
        }
    }

    /// Con qué modelo va, dicho como se habla.
    pub fn su_modelo(&self) -> String {
        if let Some(elegido) = &self.con {
            return elegido.modelo.nombre.clone();
        }
        if let Some(modelo) = &self.opencode {
            return claves::token_pass_name(modelo).map(str::to_string).unwrap_or_else(|| modelo.clone());
        }
        let de_siempre = LOS_DE_SIEMPRE.iter().find(|(valor, _)| *valor == self.modelo);
        de_siempre.map_or_else(|| modelos::nombre(&self.modelo, &Default::default()), |(_, nombre)| nombre.to_string())
    }

    /// Quién va a leer lo que se le mande: «Haiku, de tu Claude».
    pub fn de_quien(&self, locale: &str) -> String {
        let model = self.su_modelo();
        match &self.con {
            None if self.opencode.is_some() => {
                t!("helper.from", locale = locale, model = model, provider = Ia::OpenCode.nombre()).into_owned()
            }
            None => t!("helper.from_your_claude", locale = locale, model = model).into_owned(),
            Some(elegido) => {
                t!("helper.from", locale = locale, model = model, provider = elegido.proveedor.nombre).into_owned()
            }
        }
    }

    /// Lo que costaría algo de esas fichas, si va por uso y se sabe su precio. Casi todo es leer.
    pub(super) fn costaria(&self, fichas: u64) -> Option<String> {
        const DE_ESCRIBIR: f64 = 0.1;
        let (entra, sale) = self.con.as_ref()?.modelo.precio?;
        let por_ficha = (entra * (1. - DE_ESCRIBIR) + sale * DE_ESCRIBIR) / 1_000_000.;
        Some(dinero(fichas as f64 * por_ficha))
    }
}

/// "$0.02". It never looks free if it isn't.
pub(super) fn dinero(dolares: f64) -> String {
    if dolares == 0. { t!("writing_help.free").into_owned() } else { dollars(dolares) }
}

#[cfg(test)]
mod pruebas {
    use super::{Ayuda, Elegido, dinero};
    use crate::claves::{Proveedor, Suyo};

    fn con(precio: Option<(f64, f64)>) -> Ayuda {
        let proveedor = Proveedor::del_catalogo("openai", "OpenAI", None, None, None);
        let modelo = Suyo { id: "gpt-6-luna".into(), nombre: "GPT-6 Luna".into(), precio, no_guarda: false };
        Ayuda { con: Some(Elegido { proveedor, modelo }), ..Ayuda::default() }
    }

    #[test]
    fn se_dice_quien_lo_va_a_leer() {
        assert_eq!(Ayuda::default().de_quien("es"), "Haiku, de tu Claude");
        assert_eq!(Ayuda { modelo: "claude-opus-5-6".into(), ..Ayuda::default() }.su_modelo(), "Opus 5.6");
        assert_eq!(con(None).de_quien("es"), "GPT-6 Luna, de OpenAI");
        let vercel = Ayuda { opencode: Some(crate::claves::TOKEN_PASS_HELPER.into()), ..Ayuda::default() };
        assert_eq!(vercel.su_modelo(), "DeepSeek V4.1 Flash 1214");
        assert_eq!(vercel.de_quien("en"), "DeepSeek V4.1 Flash 1214 from OpenCode");
        assert!(!vercel.de_quien("en").contains("Claude"));
    }

    #[test]
    fn se_dice_lo_que_costaria_solo_si_se_sabe() {
        assert_eq!(Ayuda::default().costaria(2_000), None, "con la cuenta no se paga por uso");
        assert_eq!(con(None).costaria(2_000), None);
        assert_eq!(con(Some((0.1, 0.5))).costaria(2_000).unwrap(), "less than $0.001");
        assert_eq!(con(Some((5., 25.))).costaria(2_000).unwrap(), "$0.014");
        assert_eq!(con(Some((0., 0.))).costaria(2_000).unwrap(), "free");
        assert_eq!(dinero(1.5), "$1.50");
    }

    #[test]
    fn lo_elegido_se_guarda_y_vuelve_igual() {
        let ayuda = con(Some((0.1, 0.5)));
        let vuelve: Ayuda = serde_json::from_str(&serde_json::to_string(&ayuda).unwrap()).unwrap();
        assert_eq!(vuelve, ayuda);
    }
}
