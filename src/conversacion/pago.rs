//! Con qué se paga este chat: la cuenta de la persona o una clave suya. Lo segundo cobra por uso, y se tiene que ver.

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::*;
use rust_i18n::t;

use super::elegir::lo_elegido;
use super::{Conversacion, Toque};
use crate::charla::Pieza;
use crate::claves::{Claves, Cobro, LA_DE_WINDOWS};
use crate::guardado::Gusto;
use crate::ias::Ia;
use crate::listas::Listas;
use crate::motor::{Capacidades, FALTA_ENTRAR, Suceso};
use crate::tema::ConTintes as _;

/// How the notice that older Kiris saved starts.
const DESDE_AHORA: &str = "Desde tu próximo mensaje, ";

/// Si es lo que se dice al cambiarlo. Si se cambia otra vez sin haber escrito, se corrige en su sitio.
fn es_el_cambio(aviso: &str) -> bool {
    aviso.starts_with(t!("chat.pay.from_next_start").as_ref()) || aviso.starts_with(DESDE_AHORA)
}

/// Lo que dice una IA cuando a quien le habla no le vale la clave, o se ha quedado sin saldo. Cada una con sus palabras.
fn que_le_pasa_a_la_clave(error: &str) -> Option<bool> {
    let dice = |partes: &[&str]| partes.iter().any(|parte| error.contains(parte));
    if error == FALTA_ENTRAR || dice(&["401", "/login", "Invalid API key", "invalid_api_key", "Unauthorized", "authentication_error"]) {
        return Some(false);
    }
    dice(&["402", "Credit balance is too low", "insufficient_quota", "Insufficient Balance"]).then_some(true)
}

/// Lo que contesta Claude a lo que se le manda sin haber entrado. Las demás lo dicen nada más abrirse, y ya se entiende.
fn falta_la_cuenta(ia: Ia, error: &str) -> bool {
    ia == Ia::Claude && error.ends_with("Please run /login") && !error.starts_with("Invalid API key")
}

/// The model it goes with and the one chosen, which may not have reached its AI yet: if either costs, it does. With neither
/// known, what is said of an AI without its model.
fn either_costs(goes: Option<&str>, chosen: Option<&str>, costs: impl Fn(Option<&str>) -> bool) -> bool {
    match (goes, chosen) {
        (None, None) => costs(None),
        _ => [goes, chosen].into_iter().flatten().any(|model| costs(Some(model))),
    }
}

impl Conversacion {
    /// «Con tu clave de OpenRouter (••••1234): se paga por uso», si es que sí.
    pub(super) fn por_uso(&self, cx: &App) -> Option<String> {
        let (uso, sabe) = (self.uso(), self.sabe(cx));
        let modelo = uso.modelo.clone().or_else(|| uso.va(&sabe).map(|(modelo, _)| modelo));
        // Lo de sus ajustes lo dice ella, y no la lista de un proveedor.
        let propias = Listas::de(self.hilo.ia, &self.hilo.proyecto, cx).unwrap_or_default();
        let locale = crate::i18n::current();
        Claves::por_uso(&locale, self.hilo.ia, self.hilo.clave_de.as_deref(), modelo.as_deref(), &propias, cx)
    }

    /// Whether what it goes with is marked "Pay per use" or "May cost money" in the list of models.
    pub(super) fn may_cost(&self, cx: &App) -> bool {
        let said = Listas::de(self.hilo.ia, &self.hilo.proyecto, cx).unwrap_or_default();
        let goes = self.modelo_en_uso.clone().or_else(|| self.uso().va(&self.sabe(cx)).map(|(model, _)| model));
        either_costs(goes.as_deref(), self.hilo.modelo.as_deref(), |model| {
            Claves::cobro(self.hilo.ia, self.hilo.clave_de.as_deref(), model, &said, cx).puede_costar()
        })
    }

    /// Whether the model this chat goes with is covered by a Vercel AI Gateway Token Pass in OpenCode.
    pub(super) fn token_pass(&self, cx: &App) -> bool {
        let said = Listas::de(self.hilo.ia, &self.hilo.proyecto, cx).unwrap_or_default();
        let goes = self
            .modelo_en_uso
            .clone()
            .or_else(|| self.uso().va(&self.sabe(cx)).map(|(model, _)| model))
            .or_else(|| self.hilo.modelo.clone());
        Claves::cobro(self.hilo.ia, self.hilo.clave_de.as_deref(), goes.as_deref(), &said, cx) == Cobro::TokenPass
    }

    /// As `is_paid_per_use`, but going by the model chosen when there is one: an engine that opens says its usual one
    /// before that, and a single look could find it.
    pub(super) fn is_chosen_paid(&self, cx: &App) -> bool {
        let (ia, clave_de, chosen) = (self.hilo.ia, self.hilo.clave_de.as_deref(), self.hilo.modelo.as_deref());
        if clave_de.is_some() || chosen.is_none() {
            return self.is_paid_per_use(cx);
        }
        let said = Listas::de(ia, &self.hilo.proyecto, cx).unwrap_or_default();
        Claves::cobro(ia, clave_de, chosen, &said, cx).puede_costar()
    }

    /// The same of the engine that is open: with the key it was opened with, and the model it says it goes with.
    pub(super) fn open_one_may_cost(&self, cx: &App) -> bool {
        let said = Listas::de(self.hilo.ia, &self.hilo.proyecto, cx).unwrap_or_default();
        Claves::cobro(self.hilo.ia, self.abierta_con.as_deref(), self.modelo_en_uso.as_deref(), &said, cx).puede_costar()
    }

    /// Lo que cuenta de sí misma al abrirse. Si resulta que cobra por uso y no se sabía, se dice en el chat.
    pub(super) fn dice_lo_que_sabe(&mut self, dice: Capacidades, cx: &mut Context<Self>) {
        let (ia, proyecto) = (self.hilo.ia, self.hilo.proyecto.clone());
        let ya_se_sabia = Listas::de(ia, &proyecto, cx).is_some_and(|sabe| sabe.cobra == Some(true));
        if self.abierta_con.is_none() && dice.cobra == Some(true) && !ya_se_sabia {
            let nombre = ia.nombre();
            let dicho = t!("chat.pay.settings_key", ai = nombre).into_owned();
            self.nueva_pieza(Pieza::Aviso(dicho), cx);
        }
        Listas::apunta(ia, &proyecto, Claves::sin_lo_de_la_clave(self.abierta_con.as_deref(), dice), cx);
    }

    /// Se ha elegido pagar con otra cosa. Lo que esté haciendo ahora lo acaba como empezó.
    pub(super) fn paga_con(&mut self, gusto: &Gusto, cx: &mut Context<Self>) {
        self.cambia_de_pago(gusto, cx);
        let como = match self.por_uso(cx) {
            Some(dicho) => a_media_frase(&dicho),
            None if self.hilo.clave_de.is_some() => t!("chat.pay.local_model").into_owned(),
            None => t!("chat.pay.account", ai = self.hilo.ia.nombre()).into_owned(),
        };
        let corta = match self.has_behind() {
            false => String::new(),
            true => format!(" {}", t!("chat.pay.closes_background")),
        };
        self.di_desde_cuando(format!("{} {como}.{corta}", t!("chat.pay.from_next_start")), cx);
    }

    fn cambia_de_pago(&mut self, gusto: &Gusto, cx: &mut Context<Self>) {
        (self.hilo.modelo, self.hilo.esfuerzo) = (gusto.modelo.clone(), gusto.esfuerzo.clone());
        self.hilo.clave_de = gusto.clave_de.clone();
        self.antes = lo_elegido(&self.hilo);
        (self.modelo_en_uso, self.esfuerzo_en_uso) = (None, None);
        self.se_resiste = false;
        cx.emit(super::AvisoHilo::Cambia);
        cx.notify();
    }

    fn di_desde_cuando(&mut self, dicho: String, cx: &mut Context<Self>) {
        let ultima = self.charla.piezas.len().checked_sub(1);
        // En uno sin empezar ya lo dice el botón.
        let Some(ultima) = ultima else { return };
        match &mut self.charla.piezas[ultima] {
            Pieza::Aviso(antes) if es_el_cambio(antes) => {
                *antes = dicho;
                self.repinta(Toque::Cambia(ultima), cx);
            }
            _ => self.nueva_pieza(Pieza::Aviso(dicho), cx),
        }
    }

    /// Lo que está abierto lleva una clave que ya no es la que toca, o le falta una.
    pub(super) fn paga_de_otra_manera(&self, cx: &App) -> bool {
        let clave_de = self.hilo.clave_de.as_deref();
        let otra = self.abierta_con.as_deref() != clave_de
            || self.claves_dadas != Claves::huella(self.hilo.ia, clave_de, cx)
            || self.abierta_account != self.hilo.account;
        self.motor.is_some() && otra
    }

    /// Se cierra, y al mandar se abre con lo nuevo.
    pub(super) fn suelta_si_paga_de_otra_manera(&mut self, cx: &App) {
        if self.paga_de_otra_manera(cx) {
            self.suelta_el_motor();
            self.de_fondo.clear();
            self.permisos.clear();
        }
    }

    /// Un fallo que es de la clave, o de no haber entrado, dicho en llano y con lo que toca hacer.
    pub(super) fn si_es_de_la_clave(&self, suceso: Suceso, cx: &App) -> Suceso {
        let en_llano = |error: String| match self.abierta_con.as_deref() {
            None if falta_la_cuenta(self.hilo.ia, &error) => FALTA_ENTRAR.into(),
            None => error,
            Some(clave_de) => match que_le_pasa_a_la_clave(&error) {
                Some(sin_saldo) => Claves::no_vale(clave_de, sin_saldo, cx),
                None => error,
            },
        };
        match suceso {
            Suceso::FinTurno { error: Some(error) } => Suceso::FinTurno { error: Some(en_llano(error)) },
            Suceso::Cerrado(Some(error)) => Suceso::Cerrado(Some(en_llano(error))),
            otro => otro,
        }
    }

    /// Sin cuenta, pero con una clave en Windows: se puede seguir con ella si la persona lo dice, sabiendo que cobra.
    pub(super) fn o_con_la_de_windows(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.hilo.ia != Ia::Claude || !Claves::hay_en_windows() {
            return None;
        }
        let usa = Button::new("con-la-de-windows").small().outline().label(t!("chat.pay.use_that_key")).on_click(cx.listener(|este, _, _, cx| {
            let gusto = Gusto { clave_de: Some(LA_DE_WINDOWS.into()), ..lo_elegido(&este.hilo) };
            // Acaba de leer que cobra, y es para lo que ya ha escrito: en el chat no hay nada que añadir.
            este.cambia_de_pago(&gusto, cx);
            este.repite_en_su_sitio(cx);
        }));
        let dicho = t!("chat.pay.windows_key");
        Some(
            div()
                .h_flex()
                .flex_wrap()
                .gap(px(10.))
                .text_sm()
                .child(div().flex_1().min_w(px(240.)).text_color(cx.t().ink_soft()).child(dicho))
                .child(usa),
        )
    }
}

/// «Con tu clave…» → «con tu clave…», para seguir una frase.
fn a_media_frase(dicho: &str) -> String {
    let mut letras = dicho.chars();
    letras.next().map(|primera| primera.to_lowercase().chain(letras).collect()).unwrap_or_default()
}

#[cfg(test)]
mod pruebas {
    use super::{FALTA_ENTRAR, a_media_frase, either_costs, es_el_cambio, falta_la_cuenta, que_le_pasa_a_la_clave};
    use crate::ias::Ia;

    #[test]
    fn se_reconoce_cuando_el_fallo_es_de_la_clave() {
        for no_vale in [FALTA_ENTRAR, "Invalid API key · Please run /login", "API Error: 401 {\"type\":\"error\"}", "unexpected status 401 Unauthorized"] {
            assert_eq!(que_le_pasa_a_la_clave(no_vale), Some(false), "{no_vale}");
        }
        for sin_saldo in ["Credit balance is too low", "API Error: 402 Insufficient credits", "unexpected status 402 Payment Required"] {
            assert_eq!(que_le_pasa_a_la_clave(sin_saldo), Some(true), "{sin_saldo}");
        }
        assert_eq!(que_le_pasa_a_la_clave("API Error: 500 algo"), None);
    }

    #[test]
    fn sin_cuenta_claude_lo_dice_a_su_manera() {
        for falta in ["Not logged in · Please run /login", "Login expired · Please run /login"] {
            assert!(falta_la_cuenta(Ia::Claude, falta), "{falta}");
        }
        // Eso es de una clave que tiene en sus ajustes: entrar otra vez no la arregla.
        assert!(!falta_la_cuenta(Ia::Claude, "Invalid API key · Please run /login"));
        assert!(!falta_la_cuenta(Ia::Claude, "API Error: 500 algo") && !falta_la_cuenta(Ia::Codex, "Please run /login"));
    }

    #[test]
    fn the_notice_of_how_it_is_paid_is_recognised_also_when_an_older_kiri_wrote_it() {
        assert!(es_el_cambio("From your next message, with your Claude account."));
        assert!(es_el_cambio("Desde tu próximo mensaje, con tu cuenta de Claude."));
        assert!(!es_el_cambio("The new mode applies from your next message."));
    }

    #[test]
    fn a_model_just_chosen_counts_as_much_as_the_one_it_goes_with() {
        // As OpenCode's are marked: with no model known, it may cost.
        let costs = |model: Option<&str>| model != Some("opencode/big-pickle");
        let (free, paid) = (Some("opencode/big-pickle"), Some("opencode/gpt-6"));
        assert!(!either_costs(free, free, costs) && !either_costs(free, None, costs) && !either_costs(None, free, costs));
        assert!(either_costs(free, paid, costs) && either_costs(paid, free, costs));
        assert!(either_costs(None, None, costs));
    }

    #[test]
    fn sigue_una_frase() {
        assert_eq!(a_media_frase("Con tu clave"), "con tu clave");
        assert_eq!(a_media_frase(""), "");
    }
}
