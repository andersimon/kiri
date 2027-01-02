//! Con qué IA, qué modelo y cuánta mano va la conversación: los botones que lo dicen y lo que pasa al cambiarlo.

use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::{AvisoHilo, Conversacion, Recado, boton_de_modo, modos};
use crate::copias::Copias;
use crate::crew::Role;
use crate::flotante::Junto;
use crate::guardado::{Gusto, HiloGuardado};
use crate::ias::{Ia, Instaladas};
use crate::logos::Casa;
use crate::modelos::{Uso, para_pedir};
use crate::motor::{Capacidades, Orden, Suceso};
use crate::piezas::nombre_de;
use crate::selector::{AvisoSelector, Cual, Para, Percha, Selector, colgador};
use crate::sugerencias::{nombra, pon_aparte};
use crate::tema::ConTintes as _;

/// «Claude, Opus 5.6» o, en una columna estrecha, solo el modelo: con quién se habla ya lo dice la cabecera. Si no se
/// sabe con cuál va, solo la IA.
fn lo_que_quepa(ia: &'static str, modelo: Option<String>) -> Div {
    let Some(modelo) = modelo else { return div().truncate().child(ia) };
    // Uno justo, con la letra y el interlineado de los botones pequeños.
    const RENGLON: Rems = rems(0.875 * 1.25);
    // Van del revés para que lo que salte al renglón de abajo, que no se ve, sea la IA.
    div()
        .flex()
        .flex_row_reverse()
        .flex_wrap()
        .justify_start()
        .content_start()
        .min_w_0()
        .h(RENGLON)
        .overflow_hidden()
        .child(div().max_w_full().truncate().child(modelo))
        .child(format!("{ia}, "))
}

/// Que se ve que cobra, sin gritarlo: no es un fallo ni espera a nadie.
pub(super) fn por_uso_dicho(cx: &App) -> Div {
    etiqueta_dicho(t!("payment.per_use"), cx)
}

/// A neutral small badge for how a model is paid for.
pub(super) fn etiqueta_dicho(texto: impl Into<SharedString>, cx: &App) -> Div {
    let t = cx.t();
    div()
        .flex_none()
        .px(px(5.))
        .rounded(px(5.))
        .border_1()
        .border_color(t.line_strong())
        .text_xs()
        .line_height(rems(1.05))
        .text_color(t.ink_soft())
        .child(texto.into())
}

impl Conversacion {
    pub(super) fn uso(&self) -> Uso {
        Uso {
            gusto: lo_elegido(&self.hilo),
            modelo: self.modelo_en_uso.clone(),
            esfuerzo: self.esfuerzo_en_uso.clone(),
        }
    }

    /// Lo que enseña cada una de sus listas.
    fn para_elegir(&self, cual: Cual) -> Para {
        match cual {
            Cual::Modo => Para::Modo { puesto: self.hilo.modo.clone(), entre: modos(self.hilo.ia) },
            Cual::Otras => Para::Otras(self.hilo.ia),
            Cual::Rol => Para::Rol { puesto: self.hilo.route },
            _ => Para::Modelo { uso: self.uso(), carpeta: self.hilo.proyecto.clone() },
        }
    }

    /// Dónde cuelga la lista abierta, si es la de ese botón.
    fn percha(&self, de: Cual, cx: &App) -> Option<Percha> {
        self.selector.as_ref()?.0.read(cx).percha(de)
    }

    /// The folder this chat works in, to know at a glance which one it is. In a copy, the name is the project's, and it
    /// says that it is a copy. It cannot be changed halfway through a chat: a click opens it in Windows.
    pub(super) fn which_folder(&self, cx: &mut Context<Self>) -> AnyElement {
        /// The icon and three or four letters: in a narrow column, one still tells it from the one beside it.
        const LEAST: Pixels = px(56.);
        let folder = self.hilo.proyecto.clone();
        let copy = Copias::de(&folder, cx).map(|copy| nombre_de(&copy.proyecto));
        let name = copy.clone().unwrap_or_else(|| nombre_de(&folder));
        let explains = match &copy {
            Some(project) => t!("chat.box.folder_copy", project = project, folder = folder.display()),
            None => t!("chat.box.folder", folder = folder.display()),
        };
        let mark = copy.map(|_| div().flex_none().text_color(cx.t().ink_muted()).child(t!("chat.box.copy")));
        // One that is as short as that gives nothing away.
        let short = name.chars().count() <= 4;
        let mut button = Button::new("which-folder")
            .ghost()
            .small()
            .flex_initial()
            .min_w(if short { Pixels::ZERO } else { LEAST })
            .icon(Icon::new(IconName::Folder))
            .child(div().max_w(px(180.)).truncate().child(name))
            .children(mark)
            .tooltip(explains.clone().into_owned())
            .accessibility_label(explains.into_owned())
            .on_click(move |_, _, cx| {
                // It would come out on the screen of whoever is running the tests.
                if !cfg!(feature = "manejo") {
                    cx.open_with_system(&folder);
                }
            });
        // It gives way after the ring and before the model.
        button.style().flex_shrink = Some(30.);
        // What the button gives way to, its wrapper has to as well.
        let mut wrapper = div().flex().flex_initial().min_w(if short { Pixels::ZERO } else { LEAST }).child(button);
        wrapper.style().flex_shrink = Some(30.);
        self.with_lock_menu(wrapper, cx)
    }

    /// Auto or one role: where this chat's next messages go. A role's own chat has one fixed job and no picker.
    pub(super) fn role_pill(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.hilo.crew.is_some() {
            return None;
        }
        let (nombre, icono) = match self.hilo.route {
            None => (t!("crew.route.auto").into_owned(), IconName::Sparkles),
            Some(role) => (role.sign(), IconName::Bot),
        };
        let percha = self.percha(Cual::Rol, cx);
        let boton = Button::new("role-pill")
            .ghost()
            .small()
            .flex_none()
            .icon(Icon::new(icono))
            .label(nombre)
            .aria_expanded(percha.is_some())
            .when(percha.is_none(), |boton| boton.tooltip(t!("crew.route.pill_tip")))
            .on_click(cx.listener(|este, _, window, cx| este.abre_o_cierra(Cual::Rol, window, cx)));
        Some(colgador(percha, boton).flex_none())
    }

    /// «Pregunta antes», si es de las que se dejan decir cuánto pueden hacer solas.
    pub(super) fn cuanta_mano(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        (!modos(self.hilo.ia).is_empty()).then(|| {
            let percha = self.percha(Cual::Modo, cx);
            let boton = boton_de_modo(&self.hilo.modo, percha.is_some())
                .on_click(cx.listener(|este, _, window, cx| este.abre_o_cierra(Cual::Modo, window, cx)));
            colgador(percha, boton).flex_none()
        })
    }

    /// «Claude, Opus 5.6».
    pub(super) fn con_quien(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (uso, sabe, ia) = (self.uso(), self.sabe(cx), self.hilo.ia.nombre());
        let modelo = uso.nombre(&sabe);
        let casa = Casa::de(self.hilo.ia, modelo.as_deref());
        // En una columna estrecha no cabe, y ya lo dice al acercarse.
        let cabe = self.hueco.is_none_or(|hueco| hueco.size.width > px(560.));
        let nivel = uso.nivel(&sabe).filter(|_| cabe && modelo.is_some());
        let por_uso = self.por_uso(cx);
        let token_pass = por_uso.is_none() && self.token_pass(cx);
        let explica = match (uso.dicho(&sabe), &por_uso) {
            (Some(dicho), Some(cobra)) => format!("{dicho}. {cobra}"),
            (Some(dicho), None) => t!("chat.model.change_here", said = dicho).into_owned(),
            (None, Some(cobra)) => cobra.clone(),
            (None, None) => t!("chat.model.change").into_owned(),
        };
        let cual = Cual::Modelo(self.hilo.ia);
        // De él cuelgan los modelos y, con «/ia», las demás.
        let percha = self.percha(cual, cx).or_else(|| self.percha(Cual::Otras, cx));
        let boton = Button::new("con-quien")
            .ghost()
            .small()
            .flex_initial()
            .min_w_0()
            .accessibility_label({
                let dicho = modelo.as_ref().map_or(ia.into(), |modelo| format!("{ia}, {modelo}"));
                if por_uso.is_some() { t!("chat.model.per_use", said = dicho).into_owned() } else { dicho }
            })
            .child(casa.logo(14., cx.t().de_marca(casa, cx.t().ink())))
            .child(lo_que_quepa(ia, modelo))
            .children(nivel.map(|nivel| div().flex_none().text_color(cx.t().ink_muted()).child(nivel)))
            // También en una columna estrecha: es dinero.
            .children(por_uso.map(|_| por_uso_dicho(cx)))
            .children(token_pass.then(|| etiqueta_dicho(t!("payment.token_pass"), cx)))
            .aria_expanded(percha.is_some())
            .when(percha.is_none(), |boton| boton.tooltip(explica))
            .on_click(cx.listener(move |este, _, window, cx| este.abre_o_cierra(cual, window, cx)));
        colgador(percha, boton).flex().min_w_0()
    }

    /// El botón abre su lista y, si ya es la suya la que está abierta, la cierra.
    fn abre_o_cierra(&mut self, cual: Cual, window: &mut Window, cx: &mut Context<Self>) {
        let estaba = self.percha(cual, cx).is_some();
        self.cierra_el_selector(window, cx);
        if !estaba {
            self.abre(cual, "", window, cx);
        }
    }

    /// Con `pide` ya buscado.
    pub(super) fn abre(&mut self, cual: Cual, pide: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Claude is queried separately and Kiri Agent's catalog is local/in-process; only external adapters must start to list models.
        let ia = self.hilo.ia;
        let lo_dira = cual == Cual::Modelo(ia) && !matches!(ia, Ia::Claude | Ia::KiriAgent) && Instaladas::de(ia, cx).is_some();
        if lo_dira && !self.se_resiste && !self.la_estan_cambiando(cx) {
            self.arranca(cx);
        }
        let para = self.para_elegir(cual);
        let selector = cx.new(|cx| Selector::nuevo(para, pide, window, cx));
        let oye = cx.subscribe_in(&selector, window, Self::oye_al_selector);
        self.selector = Some((selector, oye));
        self.sugerencias.update(cx, |lista, cx| lista.cierra(cx));
        cx.notify();
    }

    fn cierra_el_selector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((selector, _)) = self.selector.take() else { return };
        // Si el teclado ya se ha ido a otra parte, allí se queda.
        if selector.focus_handle(cx).is_focused(window) {
            self.entrada.update(cx, |entrada, cx| entrada.focus(window, cx));
        }
        cx.notify();
    }

    /// La lista abierta, por encima de su botón.
    pub(super) fn selector_abierto(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (selector, _) = self.selector.as_ref()?;
        let para = self.para_elegir(selector.read(cx).cual());
        Selector::flota(selector, para, |boton| Junto::a(boton).por_encima(), cx)
    }

    fn oye_al_selector(
        &mut self,
        _: &Entity<Selector>,
        aviso: &AvisoSelector,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match aviso {
            AvisoSelector::Piensa(gusto) => return self.pon_esfuerzo(gusto, cx),
            AvisoSelector::Modelo(gusto) => self.pon_modelo(gusto, cx),
            // Sigue abierta: los modelos entre los que se elige son otros.
            AvisoSelector::Paga(gusto) if gusto.clave_de == self.hilo.clave_de => return,
            AvisoSelector::Paga(gusto) => return self.pon_modelo(gusto, cx),
            AvisoSelector::Claves => cx.emit(AvisoHilo::Claves),
            AvisoSelector::Modo(modo) => self.pon_modo(modo, cx),
            AvisoSelector::Rol(role) => self.pon_role(*role, cx),
            AvisoSelector::SigueCon(ia) => self.sigue_con(*ia, cx),
            AvisoSelector::Conecta(ia, paso) => cx.emit(AvisoHilo::Conecta(*ia, *paso)),
            // Lo demás solo se ofrece al empezar.
            AvisoSelector::Marca(_)
            | AvisoSelector::Carpeta(_)
            | AvisoSelector::OtraCarpeta
            | AvisoSelector::Pregunta(_)
            | AvisoSelector::Cierra => {}
        }
        self.cierra_el_selector(window, cx);
    }

    /// En otro hilo, al lado, con lo que haya escrito.
    pub(super) fn sigue_con(&self, ia: Ia, cx: &mut Context<Self>) {
        let texto = self.entrada.read(cx).value().to_string();
        cx.emit(AvisoHilo::SigueCon(ia, Recado { texto, adjuntos: self.adjuntos.clone() }));
    }

    /// Which role takes the next messages from here, or Auto.
    pub(super) fn pon_role(&mut self, role: Option<Role>, cx: &mut Context<Self>) {
        if self.hilo.route != role {
            self.hilo.route = role;
            cx.emit(AvisoHilo::Cambia);
            cx.notify();
        }
    }

    /// Vale desde el próximo mensaje.
    pub(super) fn pon_modelo(&mut self, gusto: &Gusto, cx: &mut Context<Self>) {
        if gusto.clave_de != self.hilo.clave_de {
            return self.paga_con(gusto, cx);
        }
        // De un proveedor puesto después de abrirla no sabe nada: al mandar se abre con él.
        if !self.trabaja() {
            self.suelta_si_paga_de_otra_manera(cx);
        }
        if self.modelo_en_uso.is_some() {
            self.antes = lo_elegido(&self.hilo);
        }
        (self.hilo.modelo, self.hilo.esfuerzo) = (gusto.modelo.clone(), gusto.esfuerzo.clone());
        let (modelo, esfuerzo) = para_pedir(gusto, &self.sabe(cx));
        // Si no se sabe cuál es, sigue con el que lleva hasta que se vuelva a abrir.
        if self.motor.is_none() || modelo.is_some() {
            (self.modelo_en_uso, self.esfuerzo_en_uso) = (None, None);
        }
        self.manda_al_motor(modelo.map(Orden::Modelo), cx);
        self.manda_al_motor(esfuerzo.map(Orden::Esfuerzo), cx);
    }

    fn pon_esfuerzo(&mut self, gusto: &Gusto, cx: &mut Context<Self>) {
        if self.esfuerzo_en_uso.is_some() {
            self.antes = lo_elegido(&self.hilo);
        }
        self.hilo.esfuerzo = gusto.esfuerzo.clone();
        self.esfuerzo_en_uso = None;
        self.manda_al_motor(gusto.esfuerzo.clone().map(Orden::Esfuerzo), cx);
    }

    /// Dice que no a ponerse así: tampoco se le pide la próxima vez que se abra.
    pub(super) fn ha_dicho_que_no(&mut self, a: &Suceso, cx: &mut Context<Self>) {
        let elegido = lo_elegido(&self.hilo);
        let queda = lo_que_queda(a, &elegido, &self.antes, &self.sabe(cx));
        self.hilo.modelo = queda.modelo.clone();
        if queda.modelo != elegido.modelo && queda.esfuerzo != elegido.esfuerzo {
            // Lo que iba a pensar era para el otro, y puede haberle hecho caso en eso.
            self.pon_esfuerzo(&queda, cx);
        }
        self.hilo.esfuerzo = queda.esfuerzo;
        cx.emit(AvisoHilo::Cambia);
    }

    /// Si no está en marcha no hace falta: se lo encuentra puesto al arrancar.
    pub(super) fn manda_al_motor(&self, orden: Option<Orden>, cx: &mut Context<Self>) {
        if let (Some(motor), Some(orden)) = (&self.motor, orden) {
            motor.dice(orden);
        }
        cx.emit(AvisoHilo::Cambia);
        cx.notify();
    }

    /// Lo que se estaba escribiendo en otro hilo. Se queda en el cuadro, sin mandarlo.
    pub fn deja_escrito(&mut self, recado: Recado, window: &mut Window, cx: &mut Context<Self>) {
        self.adjuntos = recado.adjuntos;
        self.entrada.update(cx, |entrada, cx| entrada.insert(recado.texto, window, cx));
        cx.notify();
    }

    /// Deja nombrado un archivo, o unas líneas suyas, junto a lo que ya hubiera escrito. No manda nada.
    pub fn nombra(
        &mut self,
        ruta: &Path,
        lineas: Option<(usize, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dicho = nombra(ruta, lineas, &self.hilo.proyecto, self.hilo.ia == Ia::Claude);
        self.entrada.update(cx, |entrada, cx| pon_aparte(entrada, &dicho, window, cx));
    }
}

/// Con qué modelo se ha elegido que vaya un hilo y cuánto que piense.
pub(super) fn lo_elegido(hilo: &HiloGuardado) -> Gusto {
    Gusto { ia: hilo.ia, modelo: hilo.modelo.clone(), esfuerzo: hilo.esfuerzo.clone(), clave_de: hilo.clave_de.clone() }
}

/// Lo que queda elegido si dice que no a ponerse así: lo de antes o, si ya era eso, lo suyo de siempre. Si mientras
/// tanto se ha elegido otra cosa, esa.
fn lo_que_queda(no: &Suceso, elegido: &Gusto, antes: &Gusto, sabe: &Capacidades) -> Gusto {
    let (modelo, esfuerzo) = para_pedir(elegido, sabe);
    let vuelve = if antes == elegido { Gusto::de_serie(elegido.ia) } else { antes.clone() };
    // Que no quiera ese modelo no cambia con qué se paga.
    let vuelve = Gusto { clave_de: elegido.clave_de.clone(), ..vuelve };
    match no {
        Suceso::Modelo(no) if modelo.as_ref() == Some(no) => vuelve,
        Suceso::Esfuerzo(no) if esfuerzo == *no => Gusto { esfuerzo: vuelve.esfuerzo, ..elegido.clone() },
        _ => elegido.clone(),
    }
}

#[cfg(test)]
mod pruebas {
    use super::{Capacidades, Gusto, Suceso, lo_que_queda};
    use crate::ias::Ia;
    use crate::motor::DeSiempre;

    #[test]
    fn si_dice_que_no_vuelve_lo_de_antes_y_si_ya_se_ha_elegido_otra_cosa_esa() {
        let gusto = |modelo: &str, esfuerzo: &str| {
            Gusto { modelo: Some(modelo.into()), esfuerzo: Some(esfuerzo.into()), ..Gusto::de_serie(Ia::OpenCode) }
        };
        let (modelo, piensa) = (|m: &str| Suceso::Modelo(m.into()), |n: &str| Suceso::Esfuerzo(Some(n.into())));
        let sabe = Capacidades {
            de_siempre: Some(DeSiempre { modelo: "molde".into(), esfuerzo: None }),
            ..Default::default()
        };
        let (antes, elegido) = (gusto("hogaza", "high"), gusto("roto", "low"));
        for (no, se_queda) in [
            (modelo("roto"), antes.clone()),
            (piensa("low"), gusto("roto", "high")),
            (modelo("centeno"), elegido.clone()),
            (piensa("max"), elegido.clone()),
        ] {
            assert_eq!(lo_que_queda(&no, &elegido, &antes, &sabe), se_queda, "{no:?}");
        }
        let de_siempre = Gusto::de_serie(Ia::OpenCode);
        // «El de siempre» se le pide por su nombre.
        assert_eq!(lo_que_queda(&modelo("molde"), &de_siempre, &antes, &sabe), antes);
        // Se abre con el que ya tenía, y ahora no lo quiere.
        assert_eq!(lo_que_queda(&modelo("roto"), &elegido, &elegido, &sabe), de_siempre);
        let sin_pensar = Gusto { esfuerzo: None, ..elegido.clone() };
        assert_eq!(lo_que_queda(&piensa("low"), &elegido, &elegido, &sabe), sin_pensar);
    }
}
