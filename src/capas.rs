//! La ventana va en dos capas. Debajo, lo quieto: se guarda pintado y solo se rehace si cambia algo suyo.
//! Encima, lo que se mueve: se vuelve a pintar a cada paso, sin calcular nada de lo de debajo.
//!
//! Quien lleva dentro algo que se mueve le guarda el sitio al colocarse, y sale encima con el recorte que tenía
//! allí. Por delante de las dos va lo que se pinta con `deferred`: los menús, las listas y el buscador.
//!
//! Al reaprovechar lo quieto, el motor gráfico se olvida de los mandos de la ventana: dónde se agranda, se
//! minimiza, se cierra y se coge para moverla. Por eso se los vuelve a decir la capa de encima, a cada paso.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::cached_unless_a11y;
use gpui_kit::*;

type Pinta = Rc<dyn Fn(&mut Window, &mut App)>;

/// While only a chat changes, how often everything is made again even so: what changed in a chat without anyone saying it
/// is never out of date for longer.
const ALL_AGAIN: Duration = Duration::from_millis(500);
/// How long after a chat last changed what is still goes back to being kept in one piece. The engine keeps nothing that is
/// inside a piece it makes again: while a chat changes the window goes in parts, and each chat is a piece of its own.
const IN_PARTS: Duration = Duration::from_millis(400);

/// Something that moves, with the pane it is in, if it is in one.
type Moves = (Option<EntityId>, ContentMask<Pixels>, Pinta);

#[derive(Default)]
struct Encima {
    /// Lo que se mueve y está a la vista, cada cosa con su recorte.
    pintan: Vec<Moves>,
    /// The pane that is being placed.
    pane: Option<EntityId>,
    /// What moved in each pane the last time. One that is not made again does not say it again.
    kept: HashMap<EntityId, Vec<Moves>>,
    /// The window has something new of its own, which the panes may show too.
    of_its_own: bool,
    /// The panes with a chat that were in sight the last time everything was placed.
    in_sight: HashSet<EntityId>,
    /// The last two times one of those chats changed.
    chat_changed: [Option<Instant>; 2],
    /// When all the panes were last made, and whether in this frame only those that have changed are.
    all_made: Option<Instant>,
    only_changed: bool,
    /// La barra de la ventana, sin los tres botones de la derecha.
    barra: Option<Bounds<Pixels>>,
}

impl Global for Encima {}

impl Encima {
    /// One that is not in sight changes nothing of what is painted.
    fn chat_changed(&mut self, chat: EntityId, now: Instant) {
        if self.in_sight.contains(&chat) {
            self.chat_changed = [Some(now), self.chat_changed[0]];
        }
    }

    fn in_parts(&self, now: Instant) -> bool {
        // Once is not enough: the piece that is kept would be lost for nothing.
        let lately = |changed: Option<Instant>| changed.is_some_and(|changed| now.duration_since(changed) < IN_PARTS);
        self.chat_changed.into_iter().all(lately)
    }
}

/// Lo quieto empieza a rehacerse: lo que siga a la vista volverá a guardar su sitio.
pub fn empieza(cx: &mut App) {
    let encima = cx.default_global::<Encima>();
    let now = Instant::now();
    let of_its_own = std::mem::take(&mut encima.of_its_own);
    encima.only_changed = !of_its_own && encima.all_made.is_some_and(|made| now.duration_since(made) < ALL_AGAIN);
    if !encima.only_changed {
        encima.all_made = Some(now);
    }
    encima.in_sight.clear();
    encima.kept.clear();
    for one in std::mem::take(&mut encima.pintan) {
        if let Some(pane) = one.0 {
            encima.kept.entry(pane).or_default().push(one);
        }
    }
    (encima.pane, encima.barra) = (None, None);
}

/// The window has changed, and not only a chat in it: the panes are all made again.
pub fn all_again(cx: &mut App) {
    cx.default_global::<Encima>().of_its_own = true;
}

/// A chat has changed: if it is in sight, until it stops the window goes in parts.
pub fn chat_changed(chat: EntityId, cx: &mut App) {
    cx.default_global::<Encima>().chat_changed(chat, Instant::now());
}

fn in_parts(cx: &App) -> bool {
    cx.try_global::<Encima>().is_some_and(|encima| encima.in_parts(Instant::now()))
}

/// A pane is being made: what moved in it before no longer counts.
pub fn made(pane: EntityId, cx: &mut App) {
    cx.default_global::<Encima>().kept.remove(&pane);
}

/// A chat in its place. While only another one changes it is not made again, and what moves in it goes on moving.
pub fn pane<V: Render>(view: &Entity<V>, window: &Window, cx: &mut App) -> AnyElement {
    let id = view.entity_id();
    let encima = cx.default_global::<Encima>();
    encima.in_sight.insert(id);
    let content = match encima.only_changed {
        true => cached_unless_a11y(view.clone().into(), StyleRefinement::default().size_full(), window),
        false => view.clone().into_any_element(),
    };
    let starts = move |_, _: &mut Window, cx: &mut App| cx.default_global::<Encima>().pane = Some(id);
    let ends = move |_, _: &mut Window, cx: &mut App| {
        let encima = cx.default_global::<Encima>();
        encima.pane = None;
        // It was not made again: what moved in it is still there.
        encima.pintan.extend(encima.kept.remove(&id).into_iter().flatten());
    };
    let mark = || div().absolute().size_0();
    div()
        .relative()
        .size_full()
        .child(mark().child(canvas(starts, |_, _, _, _| {})))
        .child(content)
        .child(mark().child(canvas(ends, |_, _, _, _| {})))
        .into_any_element()
}

/// Se llama al colocar lo quieto. A partir de ahí, `pinta` sale encima a cada paso.
pub fn encima(pinta: impl Fn(&mut Window, &mut App) + 'static, window: &Window, cx: &mut App) {
    let recorte = window.content_mask();
    let encima = cx.default_global::<Encima>();
    encima.pintan.push((encima.pane, recorte, Rc::new(pinta)));
}

/// Se pone dentro de la barra de la ventana, llenándola: guarda dónde está.
pub fn sitio_de_la_barra() -> impl IntoElement {
    canvas(|caja, _, cx| cx.default_global::<Encima>().barra = Some(caja), |_, _, _, _| {}).absolute().inset_0()
}

/// Los mandos de la ventana: la barra, para moverla, y lo que queda a su derecha, a partes iguales entre los tres
/// botones que pone `TitleBar`.
fn mandos(barra: Bounds<Pixels>, ancho: Pixels) -> [(WindowControlArea, Bounds<Pixels>); 4] {
    let cada = (ancho - barra.right()) / 3.;
    let boton = |cual: f32| {
        Bounds::new(point(barra.right() + cada * cual, barra.top()), size(cada, barra.size.height))
    };
    [
        (WindowControlArea::Drag, barra),
        (WindowControlArea::Min, boton(0.)),
        (WindowControlArea::Max, boton(1.)),
        (WindowControlArea::Close, boton(2.)),
    ]
}

pub struct Capas {
    debajo: AnyView,
}

impl Capas {
    pub fn sobre(debajo: impl Into<AnyView>) -> Self {
        Self { debajo: debajo.into() }
    }
}

impl Render for Capas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entera = StyleRefinement::default().size_full();
        let coloca = |_, window: &mut Window, cx: &mut App| {
            let barra = cx.default_global::<Encima>().barra;
            barra.map(|barra| {
                mandos(barra, window.viewport_size().width)
                    .map(|(mando, caja)| (mando, window.insert_hitbox(caja, HitboxBehavior::Normal)))
            })
        };
        let pinta = |_, puestos: Option<[(WindowControlArea, Hitbox); 4]>, window: &mut Window, cx: &mut App| {
            for (mando, caja) in puestos.into_iter().flatten() {
                window.insert_window_control_hitbox(mando, caja);
            }
            for (_, recorte, pinta) in cx.default_global::<Encima>().pintan.clone() {
                window.with_content_mask(Some(recorte), |window| pinta(window, cx));
            }
        };
        div()
            .relative()
            .size_full()
            .child(match in_parts(cx) {
                true => self.debajo.clone().into_any_element(),
                false => cached_unless_a11y(self.debajo.clone(), entera, window),
            })
            .child(canvas(coloca, pinta).absolute().inset_0())
    }
}

#[cfg(test)]
mod pruebas {
    use gpui_kit::{Bounds, WindowControlArea, point, px, size};

    use super::{Duration, Encima, EntityId, HashSet, Instant, mandos};

    #[test]
    fn los_botones_se_reparten_lo_que_deja_la_barra() {
        let barra = Bounds::new(point(px(12.), px(0.)), size(px(1470.), px(39.)));
        let cual = |x: f32| {
            mandos(barra, px(1584.)).into_iter().find(|(_, caja)| caja.contains(&point(px(x), px(20.)))).map(|(que, _)| que)
        };
        assert_eq!(cual(700.), Some(WindowControlArea::Drag));
        for (desde_la_derecha, boton) in
            [(85., WindowControlArea::Min), (51., WindowControlArea::Max), (17., WindowControlArea::Close)]
        {
            assert_eq!(cual(1584. - desde_la_derecha), Some(boton));
        }
        assert_eq!(cual(1583.5), Some(WindowControlArea::Close));
    }

    #[test]
    fn only_a_chat_in_sight_that_goes_on_changing_puts_the_window_in_parts() {
        let (seen, hidden) = (EntityId::from(1), EntityId::from(2));
        let (start, ms) = (Instant::now(), Duration::from_millis);
        let mut encima = Encima { in_sight: HashSet::from([seen]), ..Default::default() };
        for step in 0..10 {
            encima.chat_changed(hidden, start + ms(66 * step));
        }
        assert!(!encima.in_parts(start + ms(600)));
        encima.chat_changed(seen, start + ms(700));
        assert!(!encima.in_parts(start + ms(700)));
        encima.chat_changed(seen, start + ms(766));
        assert!(encima.in_parts(start + ms(800)));
        assert!(!encima.in_parts(start + ms(1_200)));
    }
}
