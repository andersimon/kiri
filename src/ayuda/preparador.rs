//! "Tidy up": the button with the little wolf, or Ctrl E, rewrites what is in the box right there. Under the box stays
//! one line to go back. It works the same in a chat and when starting one. Nothing is ever sent from here.

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::peticion::{Propuesta, con_cual, no_se_puede};
use super::{Ayuda, prepara, tarjeta};
use crate::guardado::Gusto;
use crate::historial::Dicho;
use crate::ias::Ia;
use crate::marca::{self, Cara};
use crate::motor::Capacidades;
use crate::tema::ConTintes as _;

actions!(ayuda, [Tidy]);

/// A model and how much it should think, as its AI calls them.
type Model = (String, Option<String>);

pub enum AvisoPreparador {
    /// The tidy version has come: whoever holds the box says what is in it now, with `arrived`.
    Arrived(Box<Propuesta>),
    /// The person asks for it in the box, from the card or the line. With the model only if they asked for that too.
    Use { proposal: Box<Propuesta>, with_model: bool },
    /// Change to the model it proposed. It never happens by itself.
    Model(Model),
    /// Back to what they had.
    Vuelve { texto: String, gusto: Option<Gusto> },
}

#[derive(Default)]
enum Como {
    #[default]
    Nada,
    /// With what was in the box when it was asked for.
    Working(String),
    /// It no longer names something they named: it is shown, and nothing is replaced unless they say so.
    Propone(Propuesta),
    /// What they have in the box changed meanwhile: theirs stays.
    Kept(Propuesta),
    NoPuede(String),
}

/// What was done to the box, so that they can go back.
struct Tidied {
    mine: String,
    put: String,
    /// The model it proposes, while they haven't taken it, and why.
    model: Option<Model>,
    why: String,
    /// What they had chosen before taking it.
    gusto: Option<Gusto>,
}

#[derive(Default)]
pub struct Preparador {
    como: Como,
    /// Stays until the message is sent or they go back.
    tidied: Option<Tidied>,
    /// Los modelos entre los que elige.
    sabe: Arc<Capacidades>,
    /// Si lo que propone es lo que ya hay puesto, no se dice como si fuera un cambio.
    ya_va_con: Option<Model>,
    /// Lo que se pidió antes ya no interesa.
    vez: u64,
    /// Las que van, si han cambiado desde que se pidió: el texto vale igual, pero el modelo era para las de antes.
    van_otras: Option<Vec<Ia>>,
}

impl EventEmitter<AvisoPreparador> for Preparador {}

/// Lo que hace falta para prepararla.
pub struct Borrador {
    pub escrito: String,
    pub antes: Vec<Dicho>,
    /// Vacío si se le va a mandar a varias a la vez: entonces no se propone modelo.
    pub sabe: Arc<Capacidades>,
    pub ya_va_con: Option<Model>,
}

/// They turned it off after having had it, or said no when it was offered.
fn turned_off(ayuda: &Ayuda) -> bool {
    !ayuda.peticion && ayuda.peticion_ofrecida
}

/// From here on, over 20 words, the button shows. Shorter ones hardly change, and Ctrl E is there for them: what gains is
/// what is long and said out loud.
const LONG: usize = 120;

/// Whether the button shows: with something worth tidying written and someone to do it. Nothing has to be turned on
/// first: pressing it is the choice.
fn shows_button(ayuda: &Ayuda, letters: usize, can: bool) -> bool {
    !turned_off(ayuda) && letters >= LONG && can
}

/// Si no dice cuánto pensar, vale con que sea el mismo modelo.
fn ya_es_ese(propuesto: &Model, puesto: Option<&Model>) -> bool {
    puesto.is_some_and(|puesto| puesto.0 == propuesto.0 && (propuesto.1.is_none() || propuesto.1 == puesto.1))
}

impl Preparador {
    pub fn is_working(&self) -> bool {
        matches!(self.como, Como::Working(_))
    }

    pub fn pide(&mut self, borrador: Borrador, cx: &mut Context<Self>) {
        let Borrador { escrito, antes, sabe, ya_va_con } = borrador;
        if self.is_working() || turned_off(&Ayuda::puesta(cx)) {
            return;
        }
        self.vez += 1;
        (self.sabe, self.ya_va_con, self.van_otras) = (sabe, ya_va_con, None);
        cx.notify();
        if let Some(porque) = no_se_puede(&escrito) {
            self.como = Como::NoPuede(t!(porque).into_owned());
            return;
        }
        let quien = match Ayuda::quien(cx) {
            Ok(quien) => quien,
            Err(porque) => return self.como = Como::NoPuede(porque),
        };
        self.como = Como::Working(escrito.clone());
        let (vez, ayuda, sabe) = (self.vez, Ayuda::puesta(cx), self.sabe.clone());
        let pide = cx.background_spawn(async move { prepara(&quien, &ayuda, &escrito, &antes, &sabe.modelos) });
        cx.spawn(async move |este, cx| {
            let traido = pide.await;
            este.update(cx, |este, cx| {
                // Aunque ya no interese, se ha gastado.
                Ayuda::cambia(cx, |ayuda| ayuda.apunta(&traido));
                if este.vez != vez {
                    return;
                }
                match traido.map(|traido| traido.que) {
                    Ok(Some(proposal)) => cx.emit(AvisoPreparador::Arrived(Box::new(proposal))),
                    Ok(None) => este.como = Como::NoPuede(t!("tidy.nothing_useful").into_owned()),
                    Err(porque) => este.como = Como::NoPuede(porque),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The answer, against what is in the box now. Returns what to put there: only if what they wrote is as it was and
    /// nothing they named is missing.
    pub fn arrived(&mut self, mut proposal: Propuesta, now: &str, cx: &mut Context<Self>) -> Option<String> {
        cx.notify();
        if let Some(others) = &self.van_otras {
            proposal.modelo = None;
            self.drop_models(&others.clone());
        }
        self.settle(proposal, now)
    }

    fn settle(&mut self, proposal: Propuesta, now: &str) -> Option<String> {
        // Cancelled, or sent meanwhile.
        let Como::Working(written) = std::mem::take(&mut self.como) else { return None };
        if !proposal.falta.is_empty() {
            self.como = Como::Propone(proposal);
        } else if written != now {
            self.como = Como::Kept(proposal);
        } else {
            let put = proposal.texto.clone();
            self.keep(now, proposal, None);
            return Some(put);
        }
        None
    }

    /// The tidy version is in the box where `before` was. `gusto` is what they had if its model was taken too.
    pub fn replaced(&mut self, before: &str, proposal: Propuesta, gusto: Option<Gusto>, cx: &mut Context<Self>) {
        self.como = Como::Nada;
        self.keep(before, proposal, gusto);
        cx.notify();
    }

    fn keep(&mut self, before: &str, proposal: Propuesta, gusto: Option<Gusto>) {
        let Propuesta { texto: put, modelo, porque: why, .. } = proposal;
        let old = self.tidied.take();
        // Tidying twice still goes back to their own words, unless they changed the tidy version in between.
        let mine = match &old {
            Some(old) if old.put == before => old.mine.clone(),
            _ => before.to_string(),
        };
        let gusto = old.and_then(|old| old.gusto).or(gusto);
        let model = modelo.filter(|model| !ya_es_ese(model, self.ya_va_con.as_ref()));
        self.tidied = Some(Tidied { mine, put, model: model.filter(|_| gusto.is_none()), why, gusto });
    }

    /// They took the proposed model: `gusto` is what they had.
    pub fn model_taken(&mut self, gusto: Gusto, cx: &mut Context<Self>) {
        if let Some(tidied) = &mut self.tidied {
            tidied.model = None;
            tidied.gusto.get_or_insert(gusto);
        }
        cx.notify();
    }

    fn drop_models(&mut self, others: &[Ia]) {
        if let Como::Propone(proposal) | Como::Kept(proposal) = &mut self.como {
            proposal.modelo = None;
        }
        if let Some(tidied) = &mut self.tidied {
            tidied.model = None;
            // Going back to the model they had still works if that AI is one of those going.
            tidied.gusto.take_if(|gusto| !others.contains(&gusto.ia));
        }
    }

    /// Se han elegido otras IA: lo que proponga de texto sigue valiendo, y el modelo no.
    pub fn van_otras(&mut self, esas: &[Ia], cx: &mut Context<Self>) {
        self.van_otras = Some(esas.to_vec());
        self.drop_models(esas);
        cx.notify();
    }

    /// Esc, or the cross of a card: stops it or takes the card away. The line to go back stays, so that what they wrote
    /// is never lost. Returns whether there was anything.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let had = self.close();
        if had {
            cx.notify();
        }
        had
    }

    fn close(&mut self) -> bool {
        self.vez += 1;
        !matches!(std::mem::take(&mut self.como), Como::Nada)
    }

    /// Sent: there is nothing to go back to.
    pub fn olvida(&mut self, cx: &mut Context<Self>) {
        self.close();
        self.tidied = None;
        cx.notify();
    }

    /// The button with the wolf and its words. `letters` is how many are written.
    pub fn boton(este: &Entity<Self>, letters: usize, cx: &App) -> Option<Button> {
        let working = este.read(cx).is_working();
        let ayuda = Ayuda::puesta(cx);
        if !working && !shows_button(&ayuda, letters, Ayuda::se_puede(cx)) {
            return None;
        }
        let (idle, busy) = (SharedString::from(t!("tidy.button")), SharedString::from(t!("tidy.busy")));
        let said = if working { busy.clone() } else { idle.clone() };
        // Both take the room of the longer one, so that nothing moves when it changes.
        let longer = if busy.chars().count() > idle.chars().count() { busy } else { idle };
        let words = div()
            .relative()
            .child(div().invisible().child(longer))
            .child(div().absolute().top_0().left_0().child(said.clone()));
        let face = if working { Cara::Atenta } else { Cara::Tranquila };
        let tip = SharedString::from(t!("tidy.tip", who = ayuda.de_quien(&crate::i18n::current())));
        let button = Button::new("tidy-up")
            .ghost()
            .small()
            .child(div().h_flex().gap(px(5.)).child(marca::lobo(18., face, cx)).child(words))
            .tooltip(tip)
            .accessibility_label(said);
        Some(button)
    }

    /// What shows above or below the box.
    pub fn tarjeta(este: &Entity<Self>, cx: &mut App) -> Option<AnyElement> {
        let cierra = |nombre: SharedString| {
            let este = este.clone();
            let al_cerrar = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                este.update(cx, |este, cx| {
                    este.dismiss(cx);
                });
            };
            (nombre, Box::new(al_cerrar) as Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>)
        };
        let close = || SharedString::from(t!("tidy.close"));
        let card = match &este.read(cx).como {
            Como::NoPuede(porque) => tarjeta::linea(porque.clone(), vec![], cierra(close()), cx),
            Como::Kept(proposal) => {
                let (entity, proposal) = (este.clone(), proposal.clone());
                let take = Button::new("use-the-tidy-one").xsmall().outline().label(t!("tidy.use_tidy"));
                let take = take.on_click(move |_, _, cx| {
                    let proposal = Box::new(proposal.clone());
                    entity.update(cx, |_, cx| cx.emit(AvisoPreparador::Use { proposal, with_model: false }));
                });
                tarjeta::linea(t!("tidy.kept").into_owned(), vec![take.into_any_element()], cierra(close()), cx)
            }
            Como::Propone(propuesta) => {
                let (propuesta, suyo) = (propuesta.clone(), este.read(cx));
                let otro = propuesta.modelo.as_ref().filter(|modelo| !ya_es_ese(modelo, suyo.ya_va_con.as_ref()));
                let otro = otro.map(|modelo| con_cual(modelo, &suyo.sabe));
                let dentro = lo_que_propone(&propuesta, otro.as_deref(), cx);
                let botones = los_botones(este, &propuesta, otro);
                tarjeta::hoja(t!("tidy.proposal"), dentro, Some(botones), cierra("".into()).1, cx)
            }
            // While it works again, the line of the time before stays where it was.
            Como::Nada | Como::Working(_) => tidied_line(este, cx)?,
        };
        Some(card)
    }
}

/// "Tidied up.", with the way back and, if it proposes another model, the button to take it.
fn tidied_line(este: &Entity<Preparador>, cx: &App) -> Option<AnyElement> {
    let preparador = este.read(cx);
    let tidied = preparador.tidied.as_ref()?;
    let back = este.clone();
    let mine = Button::new("back-to-mine").xsmall().outline().label(t!("tidy.back_to_mine"));
    let mine = mine.on_click(move |_, _, cx| {
        back.update(cx, |este, cx| {
            if let Some(tidied) = este.tidied.take() {
                cx.emit(AvisoPreparador::Vuelve { texto: tidied.mine, gusto: tidied.gusto });
            }
            este.close();
            cx.notify();
        });
    });
    let mut buttons = vec![mine.into_any_element()];
    if let Some(model) = &tidied.model {
        let (entity, model) = (este.clone(), model.clone());
        let name = con_cual(&model, &preparador.sabe);
        let why = match tidied.why.trim_end_matches('.') {
            "" => t!("tidy.would_use", model = name),
            why => t!("tidy.would_use_why", model = name, why = why),
        };
        let why = SharedString::from(why);
        let take = Button::new("use-that-model").xsmall().outline().label(t!("tidy.use_model", model = name));
        let take = take
            .tooltip(why)
            .on_click(move |_, _, cx| {
                let model = model.clone();
                entity.update(cx, |_, cx| cx.emit(AvisoPreparador::Model(model)));
            });
        buttons.push(take.into_any_element());
    }
    Some(tarjeta::fila(t!("tidy.done").into_owned(), buttons, cx))
}

fn lo_que_propone(propuesta: &Propuesta, otro: Option<&str>, cx: &App) -> Div {
    let t = cx.t();
    let porque = otro.map(|otro| match propuesta.porque.trim_end_matches('.') {
        "" => t!("tidy.would_use", model = otro).into_owned(),
        porque => t!("tidy.would_use_why", model = otro, why = porque).into_owned(),
    });
    let names = || t!("tidy.no_longer_names", names = propuesta.falta.join(", ")).into_owned();
    let falta = (!propuesta.falta.is_empty()).then(names);
    div()
        .v_flex()
        .gap_2()
        .child(div().v_flex().children(propuesta.texto.lines().map(|linea| {
            // Un renglón vacío también ocupa: separa los párrafos.
            div().min_h(rems(0.7)).child(linea.to_string())
        })))
        .children(falta.map(|dicho| div().font_weight(FontWeight::MEDIUM).child(dicho)))
        .children(porque.map(|dicho| div().text_color(t.lana_tenue()).child(dicho)))
}

fn los_botones(este: &Entity<Preparador>, propuesta: &Propuesta, otro: Option<String>) -> Div {
    let usa = |boton: Button, with_model| {
        let (este, proposal) = (este.clone(), propuesta.clone());
        boton.small().on_click(move |_, _, cx| {
            let proposal = Box::new(proposal.clone());
            este.update(cx, |_, cx| cx.emit(AvisoPreparador::Use { proposal, with_model }));
        })
    };
    let con_otro = otro.is_some();
    let entera = otro.map_or_else(|| t!("tidy.use"), |otro| t!("tidy.use_with", model = otro)).into_owned();
    div()
        .h_flex()
        .flex_wrap()
        .gap_2()
        .child(usa(Button::new("usa-la-del-lobo").primary().label(entera), con_otro))
        .when(con_otro, |fila| fila.child(usa(Button::new("solo-el-texto").ghost().label(t!("tidy.text_only")), false)))
}

#[cfg(test)]
mod pruebas {
    use super::{Ayuda, Como, LONG, Preparador, Propuesta, shows_button, ya_es_ese};
    use crate::guardado::Gusto;
    use crate::ias::Ia;

    fn proposal(text: &str, lost: &[&str]) -> Propuesta {
        let falta = lost.iter().map(|one| one.to_string()).collect();
        Propuesta { texto: text.into(), modelo: Some(("opus".into(), None)), porque: String::new(), falta }
    }

    /// Asked with `written` in the box, and answered with `tidy` when the box has `now`.
    fn answered(preparador: &mut Preparador, written: &str, now: &str, tidy: Propuesta) -> Option<String> {
        preparador.como = Como::Working(written.into());
        preparador.settle(tidy, now)
    }

    #[test]
    fn what_they_typed_meanwhile_or_named_is_never_overwritten() {
        let mut preparador = Preparador::default();
        // Changed while waiting: theirs stays and the tidy one is only offered.
        assert_eq!(answered(&mut preparador, "mine", "mine and more", proposal("Tidy", &[])), None);
        assert!(matches!(preparador.como, Como::Kept(_)) && preparador.tidied.is_none());
        // Something they named is missing: it is shown, not put, even with the box as it was.
        assert_eq!(answered(&mut preparador, "see a.rs", "see a.rs", proposal("See", &["a.rs"])), None);
        assert!(matches!(preparador.como, Como::Propone(_)) && preparador.tidied.is_none());
        // Cancelled or sent meanwhile: a late answer does nothing.
        assert!(preparador.close());
        assert_eq!(preparador.settle(proposal("Late", &[]), "mine"), None);
        assert!(matches!(preparador.como, Como::Nada));
    }

    #[test]
    fn their_own_words_are_kept_until_it_is_sent() {
        let mut preparador = Preparador::default();
        assert_eq!(answered(&mut preparador, "mine", "mine", proposal("Tidy", &[])), Some("Tidy".into()));
        let kept = |preparador: &Preparador| preparador.tidied.as_ref().map(|tidied| tidied.mine.clone());
        assert_eq!(kept(&preparador), Some("mine".into()));
        // Tidied again as it was put: still their own words. Cancelling the second one keeps them too.
        preparador.como = Como::Working("Tidy".into());
        assert!(preparador.close());
        assert_eq!(kept(&preparador), Some("mine".into()));
        assert_eq!(answered(&mut preparador, "Tidy", "Tidy", proposal("Tidier", &[])), Some("Tidier".into()));
        assert_eq!(kept(&preparador), Some("mine".into()));
        // Changed by them in between: that is what is theirs now.
        assert_eq!(answered(&mut preparador, "Tidier, mine", "Tidier, mine", proposal("Best", &[])), Some("Best".into()));
        assert_eq!(kept(&preparador), Some("Tidier, mine".into()));
        // The model is only proposed: it stays until they take it or other AIs are chosen.
        assert!(preparador.tidied.as_ref().unwrap().model.is_some());
        preparador.drop_models(&[Ia::OpenCode]);
        assert!(preparador.tidied.as_ref().unwrap().model.is_none());
    }

    #[test]
    fn going_back_to_their_model_only_while_that_ai_goes() {
        let mut preparador = Preparador::default();
        answered(&mut preparador, "mine", "mine", proposal("Tidy", &[]));
        preparador.tidied.as_mut().unwrap().gusto = Some(Gusto::de_serie(Ia::Claude));
        preparador.drop_models(&[Ia::Claude, Ia::Codex]);
        assert!(preparador.tidied.as_ref().unwrap().gusto.is_some());
        preparador.drop_models(&[Ia::OpenCode]);
        assert!(preparador.tidied.as_ref().unwrap().gusto.is_none());
    }

    #[test]
    fn who_sees_the_button() {
        let ayuda = |peticion, peticion_ofrecida| Ayuda { peticion, peticion_ofrecida, ..Ayuda::default() };
        // Nothing to turn on first, and whoever turned it on has it too.
        for seen in [ayuda(false, false), ayuda(true, true), ayuda(true, false)] {
            assert!(shows_button(&seen, LONG, true));
            assert!(!shows_button(&seen, LONG - 1, true) && !shows_button(&seen, LONG, false));
        }
        // Turned off, or said no.
        assert!(!shows_button(&ayuda(false, true), 500, true));
        // Opening the panel is not saying no.
        let mut seen = Ayuda::default();
        seen.ya_lo_ha_visto();
        assert!(shows_button(&seen, LONG, true));
    }

    #[test]
    fn el_que_ya_esta_puesto_no_es_un_cambio() {
        let con = |modelo: &str, nivel: Option<&str>| (modelo.to_string(), nivel.map(String::from));
        let puesto = con("opus", Some("high"));
        assert!(ya_es_ese(&con("opus", None), Some(&puesto)) && ya_es_ese(&puesto, Some(&puesto)));
        assert!(!ya_es_ese(&con("opus", Some("low")), Some(&puesto)) && !ya_es_ese(&con("haiku", None), Some(&puesto)));
        assert!(!ya_es_ese(&puesto, None));
    }
}
