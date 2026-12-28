//! Lo que se ve de conectar una IA: su camino, una frase que dice qué toca y sus botones. Es lo mismo en un chat al que
//! le falta la cuenta que en «Tus IA».

use std::borrow::Cow;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::camino::Camino;
use super::{Cuentas, Gestion, Paso, Situacion};
use crate::ias::{Entra, Ia, Instaladas};
use crate::tema::{ConTintes as _, FIJA};

/// El botón que hace avanzar: lo que pone y lo que empieza. `None` si no hay nada que hacer, o ya se está en ello.
pub(super) fn lo_siguiente(ia: Ia, como: Situacion, nueva: bool) -> Option<(Cow<'static, str>, Paso)> {
    match como {
        Situacion::NoEsta if ia.ficha().entra == Entra::SinCuenta => Some((t!("accounts.install"), Paso::Instala)),
        Situacion::NoEsta => Some((t!("accounts.connect"), Paso::Instala)),
        Situacion::FaltaEntrar | Situacion::NoSeSabe => Some((t!("accounts.sign_in"), Paso::Entra)),
        Situacion::HaFallado(paso) => Some((t!("accounts.try_again"), paso)),
        Situacion::Lista if nueva => Some((t!("accounts.update"), Paso::PonAlDia)),
        Situacion::Lista | Situacion::EnMarcha(_) => None,
    }
}

/// Qué pasa y qué toca, en una frase o dos.
fn frase(ia: Ia, como: Situacion, nueva: bool, hay_npm: bool, gestion: Option<&Gestion>) -> String {
    let nombre = ia.nombre();
    let sin_cuenta = ia.ficha().entra == Entra::SinCuenta;
    match como {
        Situacion::NoEsta if ia.pide_node() && !hay_npm => t!("accounts.needs_node", ai = nombre),
        Situacion::NoEsta if sin_cuenta => t!("accounts.installs_free", ai = nombre),
        Situacion::NoEsta => t!("accounts.installs", ai = nombre),
        Situacion::FaltaEntrar => t!("accounts.sign_in_needed", ai = nombre),
        Situacion::NoSeSabe => t!("accounts.maybe_signed_in", ai = nombre),
        Situacion::Lista if nueva => t!("accounts.newer", ai = nombre),
        Situacion::Lista => t!("accounts.is_ready", ai = nombre),
        Situacion::EnMarcha(Paso::Instala) => t!("accounts.installing_ai", ai = nombre),
        Situacion::EnMarcha(Paso::PonAlDia) => t!("accounts.updating_ai", ai = nombre),
        Situacion::EnMarcha(Paso::Entra) if gestion.is_some_and(|gestion| gestion.codigo.is_some()) => {
            t!("accounts.type_code")
        }
        Situacion::EnMarcha(Paso::Entra) => t!("accounts.browser_opens"),
        Situacion::HaFallado(paso) => {
            let que = match paso {
                Paso::Instala => t!("accounts.not_installed", ai = nombre),
                Paso::Entra => t!("accounts.not_signed_in", ai = nombre),
                Paso::PonAlDia => t!("accounts.not_updated", ai = nombre),
            };
            let porque = gestion.and_then(|gestion| gestion.fallo.as_deref()).unwrap_or_default();
            return [&*que, porque].join(" ").trim().to_string();
        }
    }
    .into_owned()
}

type AlPedir = Rc<dyn Fn(Paso, &mut Window, &mut App)>;

/// Con `al_pedir` se empieza cada paso: poner una IA al día es cosa del taller, que antes tiene que cerrarla.
#[derive(IntoElement)]
pub struct Conexion {
    id: ElementId,
    ia: Ia,
    al_pedir: AlPedir,
}

pub fn conexion(
    id: impl Into<ElementId>,
    ia: Ia,
    al_pedir: impl Fn(Paso, &mut Window, &mut App) + 'static,
) -> Conexion {
    Conexion { id: id.into(), ia, al_pedir: Rc::new(al_pedir) }
}

impl RenderOnce for Conexion {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (ia, como) = (self.ia, Cuentas::como_esta(self.ia, cx));
        let camino = window.use_keyed_state(self.id.clone(), cx, |_, _| Camino::nuevo(ia, como));
        camino.update(cx, |camino, cx| camino.va(ia, como, cx));
        let (t, nueva) = (cx.t(), Cuentas::hay_nueva(ia, cx));
        let gestion = Cuentas::gestion(ia, cx);
        let dicho = frase(ia, como, nueva, Instaladas::npm(cx).is_some(), gestion);
        let en_marcha = matches!(como, Situacion::EnMarcha(_));
        let (enlace, codigo) = gestion.map(|g| (g.enlace.clone(), g.codigo.clone())).unwrap_or_default();
        let orden = gestion.filter(|_| en_marcha).map(|gestion| gestion.orden.clone());
        let queda_el_codigo = en_marcha && gestion.is_some_and(|gestion| gestion.le_queda_el_codigo(ia));
        let mal = matches!(como, Situacion::HaFallado(_));

        let siguiente = lo_siguiente(ia, como, nueva).map(|(nombre, paso)| {
            let al_pedir = self.al_pedir.clone();
            Button::new("siguiente").primary().small().label(nombre).on_click(move |_, window, cx| al_pedir(paso, window, cx))
        });
        let copia = |que: String, id: &'static str, nombre: Cow<'static, str>| {
            Button::new(id).small().outline().label(nombre).on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(que.clone()));
            })
        };
        let abre = enlace.clone().filter(|_| en_marcha).map(|enlace| {
            Button::new("abre").small().outline().label(t!("accounts.open_again")).on_click(move |_, _, cx| cx.open_url(&enlace))
        });
        let copia_el_enlace = enlace.filter(|_| en_marcha && codigo.is_none()).map(|enlace| copia(enlace, "copia", t!("accounts.copy_link")));
        let copia_el_codigo = codigo.clone().filter(|_| en_marcha).map(|codigo| copia(codigo, "copia-codigo", t!("accounts.copy_code")));
        let con_codigo = queda_el_codigo.then(|| {
            Button::new("con-codigo")
                .small()
                .ghost()
                .label(t!("accounts.does_not_open"))
                .tooltip(t!("accounts.use_code"))
                .on_click(move |_, _, cx| Cuentas::entra_con_codigo(ia, cx))
        });
        let deja = (en_marcha || mal).then(|| {
            let nombre = if mal { t!("accounts.give_up") } else { t!("accounts.cancel") };
            Button::new("deja").small().ghost().label(nombre).on_click(move |_, _, cx| Cuentas::cancela(ia, cx))
        });
        let hay_botones = siguiente.is_some() || en_marcha || mal;
        div()
            .id(self.id)
            .v_flex()
            .w_full()
            .min_w_0()
            .gap(px(10.))
            .child(div().max_w(px(420.)).child(camino))
            .child(div().min_w_0().line_height(rems(1.4)).when(mal, |frase| frase.text_color(t.grana())).child(dicho))
            .children(codigo.filter(|_| en_marcha).map(|codigo| {
                div().font_family(FIJA).text_size(rems(1.7)).line_height(rems(2.1)).text_color(t.azul_letra()).child(codigo)
            }))
            .when(hay_botones, |caja| {
                let botones = div().h_flex().flex_wrap().gap_2().children(siguiente).children(copia_el_codigo).children(abre);
                caja.child(botones.children(copia_el_enlace).children(con_codigo).children(deja))
            })
            .children(orden.map(|orden| {
                div().min_w_0().truncate().font_family(FIJA).text_xs().text_color(t.lana_tenue()).child(orden)
            }))
    }
}

#[cfg(test)]
mod pruebas {
    use super::{Paso, Situacion, frase, lo_siguiente};
    use crate::ias::Ia;

    #[test]
    fn siempre_se_sabe_que_boton_sigue() {
        let sigue = |ia, como, nueva| lo_siguiente(ia, como, nueva).map(|(nombre, _)| nombre.into_owned());
        let said = |text: &str| Some(text.to_string());
        assert_eq!(sigue(Ia::Claude, Situacion::NoEsta, false), said("Connect"));
        assert_eq!(sigue(Ia::OpenCode, Situacion::NoEsta, false), said("Install"));
        assert_eq!(sigue(Ia::Claude, Situacion::FaltaEntrar, true), said("Sign in with my account"));
        assert_eq!(sigue(Ia::Claude, Situacion::Lista, true), said("Update"));
        assert_eq!(sigue(Ia::Claude, Situacion::Lista, false), None);
        assert_eq!(sigue(Ia::Claude, Situacion::EnMarcha(Paso::Entra), true), None);
        assert_eq!(lo_siguiente(Ia::Claude, Situacion::HaFallado(Paso::Entra), false), Some(("Try again".into(), Paso::Entra)));
    }

    #[test]
    fn si_hace_falta_otro_programa_se_dice_antes_de_empezar() {
        let dice = |ia, hay_npm| frase(ia, Situacion::NoEsta, false, hay_npm, None);
        assert!(dice(Ia::Gemini, false).contains("Node.js"));
        assert!(!dice(Ia::Gemini, true).contains("Node.js") && !dice(Ia::Claude, false).contains("Node.js"));
        assert!(dice(Ia::OpenCode, true).contains("without an account"));
    }
}
