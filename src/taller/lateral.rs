//! La barra de la izquierda: los hilos de cada carpeta, o los archivos de la que se mira.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Icon, Selectable as _, Sizable as _, StyledExt as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::carry::{Carried, label};
use super::{BuscaEnTodos, Taller, Vista, Vivo};
use crate::conversacion::FocusView;
use crate::copias::{Copia, Copias};
use crate::disco::Clase;
use crate::discord::Discord;
use crate::guardado::{Finish, HiloGuardado, Tema};
use crate::hilo::{Estado, glifo};
use crate::gasto;
use crate::ias::Ia;
use crate::paleta::{Cosa, Dibujo, Eleccion, Grupo, Mando};
use crate::piezas::{Pulsable as _, boton, hace_en, nombre_de};
use crate::selector::colgador;
use crate::tema::ConTintes as _;
use crate::tray::OnClose;
use crate::updates::Mode;

/// Los hilos que se ven de cada carpeta antes de pedir más.
const DE_ENTRADA: usize = 9;

impl Taller {
    pub(super) fn lateral(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.t();
        let pestana = |id: &'static str, nombre: Cow<'static, str>, vista: Vista, este: &Self, cx: &mut Context<Self>| {
            let puesta = este.vista == vista;
            let nombre = SharedString::from(nombre);
            Button::new(id)
                .ghost()
                .small()
                .accessibility_label(nombre.clone())
                .selected(puesta)
                .child(div().text_color(if puesta { t.ink() } else { t.ink_muted() }).child(nombre))
                .on_click(cx.listener(move |este, _, window, cx| {
                    if vista == Vista::Buscar {
                        return este.al_buscar_en_todos(&BuscaEnTodos, window, cx);
                    }
                    este.vista = vista;
                    este.suelta_la_lista(window, cx);
                    cx.notify();
                }))
        };
        let crea = |id: &'static str, nombre: Cow<'static, str>, icono: IconName, clase: Clase, cx: &mut Context<Self>| {
            boton(id, icono, nombre).on_click(cx.listener(move |este, _, window, cx| este.crea_aqui(clase, window, cx)))
        };
        div()
            .v_flex()
            .size_full()
            .child(
                div()
                    .h_flex()
                    .flex_none()
                    .gap_1()
                    .min_h(px(40.))
                    .py(px(4.))
                    .pl_2()
                    .pr_2()
                    // With large text in a narrow sidebar the views take two lines, and the buttons stay in sight.
                    .child(
                        div()
                            .h_flex()
                            .flex_1()
                            .min_w_0()
                            .flex_wrap()
                            .gap_1()
                            .child(pestana("threads", t!("sidebar.threads"), Vista::Hilos, self, cx))
                            .child(pestana("files", t!("sidebar.files"), Vista::Archivos, self, cx))
                            .child(pestana("search", t!("sidebar.search"), Vista::Buscar, self, cx)),
                    )
                    .map(|fila| match self.vista {
                        Vista::Hilos | Vista::Buscar => fila.child(
                            boton("nuevo", IconName::SquarePen, t!("sidebar.new_thread"))
                                .on_click(cx.listener(|este, _, window, cx| este.hilo_nuevo(window, cx))),
                        ),
                        Vista::Archivos => fila.when(self.memoria.proyecto.is_some(), |fila| {
                            fila.child(crea("new-file", t!("sidebar.new_file"), IconName::FilePlus, Clase::Archivo, cx))
                                .child(crea("new-folder", t!("sidebar.new_folder"), IconName::FolderPlus, Clase::Carpeta, cx))
                        }),
                    }),
            )
            .child(match self.vista {
                Vista::Hilos => self.lista_de_hilos(cx).into_any_element(),
                Vista::Archivos => self.lista_de_archivos(cx).into_any_element(),
                Vista::Buscar => div()
                    .v_flex()
                    .flex_1()
                    .min_h_0()
                    .children(self.de_que_copia(cx))
                    .children(self.rastreo.as_ref().map(|(rastreo, _)| rastreo.clone()))
                    .into_any_element(),
            })
            .children(self.la_oferta(cx).filter(|_| self.vista == Vista::Hilos))
            .child(self.pie_del_lateral(cx))
    }

    // -----------------------------------------------------------------------------------------
    // Los hilos

    fn lista_de_hilos(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.t();
        let vacia = self.memoria.proyectos.is_empty();
        div()
            .id("hilos")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_2()
            .pb_4()
            .when(vacia, |lista| {
                lista.child(
                    div()
                        .px_2()
                        .pt_2()
                        .text_sm()
                        .text_color(t.ink_muted())
                        .child(t!("sidebar.empty").into_owned()),
                )
            })
            .children(self.memoria.proyectos.iter().map(|proyecto| self.carpeta(proyecto, cx)))
    }

    fn carpeta(&self, proyecto: &Path, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.t();
        let ruta: PathBuf = proyecto.to_path_buf();
        let plegado = self.plegados.contains(proyecto);
        let mut hilos = group_threads_for_project(&self.memoria.hilos, |path| Copias::proyecto_de(path, cx) == proyecto);
        let total = hilos.len();
        if !self.enteros.contains(proyecto) {
            hilos.truncate(DE_ENTRADA);
        }
        let sobran = total - hilos.len();
        let filas: Vec<AnyElement> =
            if plegado { vec![] } else { hilos.into_iter().map(|hilo| self.renglon_de_hilo(hilo, cx)).collect() };
        let clave = SharedString::from(ruta.to_string_lossy().into_owned());
        let este = cx.entity().downgrade();
        div()
            .v_flex()
            .pt_2()
            .child(
                div()
                    .id(clave.clone())
                    .group("carpeta")
                    .h_flex()
                    .gap_1()
                    .h(px(30.))
                    .pl_2()
                    .pr_1()
                    .rounded(px(7.))
                    .cursor_pointer()
                    .hover(|fila| fila.bg(t.raised()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.ink_soft())
                            .child(nombre_de(proyecto)),
                    )
                    .when(plegado && total > 0, |fila| {
                        fila.child(div().text_xs().text_color(t.ink_muted()).child(total.to_string()))
                    })
                    .child(
                        div().h_flex().invisible().group_hover("carpeta", |b| b.visible()).child(
                            boton(SharedString::from(format!("en-{clave}")), IconName::Plus, t!("sidebar.new_thread_here"))
                                .xsmall()
                                .on_click(cx.listener({
                                    let ruta = ruta.clone();
                                    move |este, _, window, cx| {
                                        cx.stop_propagation();
                                        este.pasa_a_proyecto(ruta.clone(), window, cx);
                                        este.hilo_nuevo(window, cx);
                                    }
                                })),
                        ),
                    )
                    .child(
                        Icon::new(if plegado { IconName::ChevronRight } else { IconName::ChevronDown })
                            .xsmall()
                            .text_color(t.ink_muted()),
                    )
                    .on_click(cx.listener({
                        let ruta = ruta.clone();
                        move |este, _, _, cx| {
                            if !este.plegados.remove(&ruta) {
                                este.plegados.insert(ruta.clone());
                            }
                            cx.notify();
                        }
                    }))
                    .context_menu({
                        let ruta = ruta.clone();
                        move |menu, _, _| {
                            let (este, otra, ruta, donde) = (este.clone(), este.clone(), ruta.clone(), ruta.clone());
                            menu.item(PopupMenuItem::new(t!("sidebar.work_here")).icon(Icon::new(IconName::FolderOpen)).on_click(
                                move |_, window, cx| {
                                    este.update(cx, |este, cx| este.pasa_a_proyecto(ruta.clone(), window, cx)).ok();
                                },
                            ))
                            .item(PopupMenuItem::new(t!("sidebar.remove")).icon(Icon::new(IconName::Trash)).danger().on_click(
                                move |_, window, cx| {
                                    otra.update(cx, |este, cx| este.pregunta_por_la_carpeta(donde.clone(), window, cx)).ok();
                                },
                            ))
                        }
                    }),
            )
            .children(filas)
            .when(!plegado && total == 0, |caja| {
                caja.child(div().px_2().py_1().text_sm().text_color(t.ink_muted()).child(t!("sidebar.no_threads").into_owned()))
            })
            .when(!plegado && sobran > 0, |caja| {
                caja.child(
                    Button::new(SharedString::from(format!("mas-{clave}")))
                        .ghost()
                        .small()
                        .child(div().w_full().text_color(t.ink_muted()).child(t!("sidebar.show_more", count = sobran).into_owned()))
                        .on_click(cx.listener(move |este, _, _, cx| {
                            este.enteros.insert(ruta.clone());
                            cx.notify();
                        })),
                )
            })
    }

    fn pregunta_por_la_carpeta(&mut self, proyecto: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let este = cx.entity().downgrade();
        let (hilos, terminales) = self.a_medias(|hilo| Copias::proyecto_de(&hilo.proyecto, cx) == proyecto, cx);
        let mut detalle = t!("dialog.remove_folder").into_owned();
        if Copias::todas(cx).iter().any(|copia| copia.proyecto == proyecto) {
            detalle = format!("{detalle} {}", t!("dialog.remove_folder_copies"));
        }
        if let Some(corta) = super::que_se_corta(&hilos, &[], 0, &terminales) {
            detalle = format!("{detalle}\n{corta}");
        }
        super::pregunta(
            t!("dialog.remove_folder_title", name = nombre_de(&proyecto)).into_owned(),
            detalle,
            t!("dialog.remove_it"),
            window,
            cx,
            move |window, cx| {
                este.update(cx, |este, cx| este.olvida_proyecto(&proyecto, window, cx)).ok();
            },
        );
    }

    fn renglon_de_hilo(&self, hilo: &HiloGuardado, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.t();
        let id = hilo.id;
        let estado = self.estado(id, cx);
        let unread = hilo.unread || estado == Estado::Lista;
        let color = estado.color(&t);
        let activo = self.mesa.delante().is_some_and(|hueco| Some(hueco.id) == self.hueco_de(id));
        let en_la_mesa = self.hueco_de(id).is_some();
        if let Some((cual, entrada, _)) = &self.renombra
            && *cual == id
        {
            return div().py_1().child(Input::new(entrada).small()).into_any_element();
        }
        let titulo = self.titulo(id, cx);
        let palabra = self.palabra(id, cx);
        let cuando = if hilo.ia == Ia::Terminal { String::new() } else { hace_en(hilo.cuando, &crate::i18n::current()) };
        let con_quien = self.who(hilo, cx);
        let resumen = match self.vivos.get(&id) {
            Some(Vivo::Charla(charla)) => charla.read(cx).resumen(),
            _ => String::new(),
        };
        let este = cx.entity().downgrade();
        // On one that is not on the table, the mouse shows how to open it beside, over the end of its title: nothing moves.
        let group = SharedString::from(format!("hilo-{id}"));
        let beside = (!en_la_mesa).then(|| {
            div()
                .absolute()
                .top(px(5.))
                .right(px(4.))
                .invisible()
                .group_hover(group.clone(), |button| button.visible())
                .rounded(px(7.))
                .bg(t.raised())
                // Neither the click nor the drag of the row.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(boton(("beside", id), IconName::Columns2, t!("sidebar.open_beside")).xsmall().on_click(cx.listener(
                    move |este, _, window, cx| {
                        cx.stop_propagation();
                        este.abre_hilo(id, true, window, cx);
                    },
                )))
        });
        div()
            .id(("hilo", id))
            .group(group)
            .relative()
            .pulsable(if palabra.is_empty() { titulo.clone() } else { format!("{titulo}. {palabra}") })
            .on_drag(Carried::Chat(id), label(titulo.clone()))
            // A click with an unsteady hand is taken for a drag after two pixels: let go of on its own row, it was a click.
            .on_drop(cx.listener(move |este, carried: &Carried, window, cx| {
                if matches!(carried, Carried::Chat(own) if *own == id) {
                    este.abre_hilo(id, window.modifiers().control, window, cx);
                }
            }))
            .h_flex()
            .items_start()
            .gap_2()
            .px_2()
            .py(px(7.))
            // A role's chat hangs from the one above.
            .when(hilo.crew.is_some(), |row| row.ml(px(16.)))
            .rounded(px(7.))
            .cursor_pointer()
            .when(activo, |fila| fila.bg(t.selected()))
            .when(!activo, |fila| fila.hover(|fila| fila.bg(t.raised())))
            .child(div().h(px(20.)).h_flex().child(glifo(estado, color, cx)))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .line_height(px(20.))
                                    .text_size(rems(0.94))
                                    .text_color(if en_la_mesa || estado.te_llama() || unread { t.ink() } else { t.ink_soft() })
                                    .child(titulo.clone()),
                            )
                            .when(unread && !activo, |row| {
                                row.child(div().flex_none().size(px(6.)).rounded_full().bg(t.ink()))
                            }),
                    )
                    .child(
                        div()
                            .h_flex()
                            .gap_2()
                            .text_xs()
                            .line_height(px(17.))
                            .text_color(if activo { t.ink_soft() } else { t.ink_muted() })
                            .child(div().min_w_0().truncate().child(con_quien))
                            .child(div().flex_1())
                            .child(if palabra.is_empty() {
                                div().flex_none().child(cuando)
                            } else {
                                div().flex_none().text_color(color).child(palabra.clone())
                            }),
                    ),
            )
            .children(beside)
            .tooltip(move |window, cx| {
                let dicho = if resumen.is_empty() || resumen == palabra { titulo.clone() } else { format!("{titulo}\n{resumen}") };
                Tooltip::new(dicho).build(window, cx)
            })
            .on_click(cx.listener(move |este, clic: &ClickEvent, window, cx| {
                este.abre_hilo(id, clic.modifiers().control, window, cx);
            }))
            .on_aux_click(cx.listener(move |este, clic: &ClickEvent, window, cx| {
                if clic.is_middle_click() {
                    este.abre_hilo(id, true, window, cx);
                }
            }))
            .context_menu(move |menu, _, cx| Self::menu_de_un_hilo(menu, este.clone(), id, cx))
            .into_any_element()
    }

    /// Its AI, and whose copy it works in, if in one.
    pub(super) fn who(&self, hilo: &HiloGuardado, cx: &App) -> String {
        let name = if hilo.ia == Ia::Terminal { "PowerShell" } else { hilo.ia.nombre() };
        match Copias::de(&hilo.proyecto, cx) {
            None => name.to_string(),
            Some(copy) if copy.de == name => t!("sidebar.in_its_copy", who = name).into_owned(),
            Some(copy) => t!("sidebar.in_copy_of", who = name, other = copy.de).into_owned(),
        }
    }

    pub(super) fn empieza_a_renombrar(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.memoria.lateral = true;
        self.vista = Vista::Hilos;
        let titulo = self.titulo(id, cx);
        let entrada = cx.new(|cx| InputState::new(window, cx).default_value(titulo));
        entrada.update(cx, |entrada, cx| entrada.focus(window, cx));
        let oye = cx.subscribe_in(&entrada, window, move |este, entrada, suceso: &InputEvent, window, cx| {
            if !matches!(suceso, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                return;
            }
            let nuevo = entrada.read(cx).value().trim().to_string();
            if este.renombra.take().is_some() && !nuevo.is_empty() {
                este.renombrado(id, nuevo, cx);
            }
            if matches!(suceso, InputEvent::PressEnter { .. }) {
                este.vuelve(window, cx);
            }
            cx.notify();
        });
        self.renombra = Some((id, entrada, oye));
        cx.notify();
    }

    fn renombrado(&mut self, id: u64, titulo: String, cx: &mut Context<Self>) {
        if titulo == self.titulo(id, cx) {
            return;
        }
        if let Some(hilo) = self.guardado_mut(id) {
            hilo.titulo = titulo.clone();
            hilo.titulo_a_mano = true;
        }
        if let Some(Vivo::Charla(charla)) = self.vivos.get(&id) {
            charla.clone().update(cx, |charla, cx| {
                charla.hilo.titulo = titulo;
                charla.hilo.titulo_a_mano = true;
                cx.notify();
            });
        }
        self.guarda(cx);
    }

    /// Si se mira una copia del proyecto, de quién es.
    pub(super) fn de_que_copia(&self, cx: &App) -> Option<Div> {
        let copia = self.en_copia.as_ref()?;
        let dicho = t!("sidebar.copy_of", name = copia.de).into_owned();
        Some(div().flex_none().px_4().pb_2().text_sm().text_color(cx.t().ink_muted()).child(dicho))
    }

    // -----------------------------------------------------------------------------------------
    // El pie: lo gastado del plan y los ajustes

    fn pie_del_lateral(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.t();
        let este = cx.entity().downgrade();
        let (tema, letra, en_discord) = (self.memoria.tema, self.memoria.letra, self.memoria.show_in_discord);
        let docker_host = self.memoria.decepticon_docker_host;
        let focus = self.memoria.focus_view;
        let on_close = self.memoria.on_close;
        let updates = self.memoria.updates.mode;
        let finish = self.memoria.finish();
        div()
            .h_flex()
            .flex_none()
            .gap_1()
            .px_2()
            .py(px(7.))
            .border_t_1()
            .border_color(t.line())
            .child(self.lo_gastado(cx))
            .child(
                boton("ajustes", IconName::Settings, t!("sidebar.settings")).dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, window, cx| {
                    let temas = [
                        (t!("sidebar.theme_atlantic"), Tema::Atlantic),
                        (t!("sidebar.theme_black"), Tema::Negro),
                        (t!("sidebar.theme_white"), Tema::Blanco),
                        (t!("sidebar.theme_system"), Tema::Sistema),
                    ];
                    let (ias, claves, ayuda) = (este.clone(), este.clone(), este.clone());
                    let (sistema, movil, crew) = (este.clone(), este.clone(), este.clone());
                    let menu = menu
                        .item(PopupMenuItem::new(t!("sidebar.your_ais")).icon(Icon::new(IconName::Bot)).on_click(move |_, window, cx| {
                            ias.update(cx, |este, cx| este.abre_tus_ias(None, None, window, cx)).ok();
                        }))
                        .item(PopupMenuItem::new(t!("sidebar.keys")).icon(Icon::new(IconName::KeyRound)).on_click(
                            move |_, window, cx| {
                                claves.update(cx, |este, cx| este.abre_las_claves(window, cx)).ok();
                            },
                        ))
                        .item(PopupMenuItem::new(t!("sidebar.crew")).icon(Icon::new(IconName::Bot)).on_click(
                            move |_, window, cx| {
                                crew.update(cx, |este, cx| este.open_crew(window, cx)).ok();
                            },
                        ))
                        .item(PopupMenuItem::new(t!("sidebar.writing_help")).icon(Icon::new(IconName::Sparkles)).on_click(
                            move |_, window, cx| {
                                ayuda.update(cx, |este, cx| este.abre_la_ayuda(window, cx)).ok();
                            },
                        ))
                        .item(PopupMenuItem::new(t!("sidebar.your_setup")).icon(Icon::new(IconName::SlidersHorizontal)).on_click(
                            move |_, window, cx| {
                                sistema.update(cx, |este, cx| este.abre_tu_sistema(window, cx)).ok();
                            },
                        ))
                        .item(PopupMenuItem::new(t!("sidebar.phone")).icon(Icon::new(IconName::Smartphone)).on_click(
                            move |_, window, cx| {
                                movil.update(cx, |este, cx| este.abre_el_movil(window, cx)).ok();
                            },
                        ))
                        .separator();
                    let menu = temas.into_iter().fold(menu, |menu, (nombre, cual)| {
                        let este = este.clone();
                        menu.item(PopupMenuItem::new(nombre).checked(tema == cual).on_click(move |_, window, cx| {
                            este.update(cx, |este, cx| este.cambia_tema(cual, window, cx)).ok();
                        }))
                    });
                    let finishes = este.clone();
                    let menu = menu.submenu(t!("sidebar.finish"), window, cx, move |menu, _, _| {
                        let ways = [
                            (t!("sidebar.finish_silk"), Finish::Silk),
                            (t!("sidebar.finish_grain"), Finish::Grain),
                            (t!("sidebar.finish_clean"), Finish::Clean),
                        ];
                        ways.into_iter().fold(menu, |menu, (name, how)| {
                            let este = finishes.clone();
                            menu.item(PopupMenuItem::new(name).checked(finish == how).on_click(move |_, _, cx| {
                                este.update(cx, |este, cx| este.sets_finish(how, cx)).ok();
                            }))
                        })
                    });
                    let kept = este.clone();
                    let menu = menu.submenu(t!("sidebar.updates"), window, cx, move |menu, _, _| {
                        let ways = [
                            (t!("sidebar.updates_tell"), Mode::Tell),
                            (t!("sidebar.updates_itself"), Mode::Itself),
                            (t!("sidebar.updates_never"), Mode::Never),
                        ];
                        let menu = ways.into_iter().fold(menu, |menu, (name, how)| {
                            let este = kept.clone();
                            menu.item(PopupMenuItem::new(name).checked(updates == how).on_click(move |_, window, cx| {
                                este.update(cx, |este, cx| este.sets_updates(how, window, cx)).ok();
                            }))
                        });
                        let este = kept.clone();
                        menu.separator().item(PopupMenuItem::new(t!("sidebar.updates_look")).on_click(move |_, window, cx| {
                            este.update(cx, |este, cx| este.looks_for_updates(true, window, cx)).ok();
                        }))
                    });
                    let ways = [(t!("sidebar.keep_in_tray"), OnClose::Tray), (t!("sidebar.close_asking"), OnClose::Ask)];
                    let menu = menu.separator().label(t!("sidebar.on_close"));
                    let menu = ways.into_iter().fold(menu, |menu, (name, how)| {
                        let este = este.clone();
                        menu.item(PopupMenuItem::new(name).checked(on_close == how).on_click(move |_, _, cx| {
                            este.update(cx, |este, cx| este.sets_on_close(how, cx)).ok();
                        }))
                    });
                    let size = este.clone();
                    let menu = menu
                        .separator()
                        .item(PopupMenuItem::new(t!("sidebar.focus_view")).checked(focus).on_click(|_, _, cx| {
                            FocusView::switch(cx);
                        }))
                        .item(PopupMenuItem::new(t!("sidebar.text_size", size = letra)).on_click(move |_, window, cx| {
                            size.update(cx, |este, cx| este.open_text_size(window, cx)).ok();
                        }));
                    let docker_toggle = este.clone();
                    let docker_item = PopupMenuItem::element(|_, cx| {
                        let shown = div().text_xs().text_color(cx.t().ink_muted()).child(t!("sidebar.decepticon_docker_host_help"));
                        div().v_flex().py(px(3.)).child(t!("sidebar.decepticon_docker_host")).child(shown)
                    });
                    let docker_label = format!("{}. {}", t!("sidebar.decepticon_docker_host"), t!("sidebar.decepticon_docker_host_help"));
                    let menu = menu.separator().item(docker_item.accessibility_label(docker_label).checked(docker_host).on_click(
                        move |_, _, cx| {
                            docker_toggle.update(cx, |este, cx| este.toggle_decepticon_docker_host(cx)).ok();
                        },
                    ));
                    let este = este.clone();
                    menu.when(Discord::se_puede(), |menu| {
                        // Under its name, what others would see.
                        let item = PopupMenuItem::element(|_, cx| {
                            let shown = div().text_xs().text_color(cx.t().ink_muted()).child(t!("sidebar.discord_shows"));
                            div().v_flex().py(px(3.)).child(t!("sidebar.show_in_discord")).child(shown)
                        });
                        let name = format!("{}. {}", t!("sidebar.show_in_discord"), t!("sidebar.discord_shows"));
                        menu.separator().item(item.accessibility_label(name).checked(en_discord).on_click(move |_, _, cx| {
                            este.update(cx, |este, cx| este.cambia_discord(cx)).ok();
                        }))
                    })
                }),
            )
    }

    /// Una línea por IA. Al tocarlas sale el detalle.
    fn lo_gastado(&self, cx: &mut Context<Self>) -> Div {
        let gastos = self.gastos();
        if gastos.is_empty() {
            return div().flex_1();
        }
        let t = cx.t();
        let percha = self.gasto.as_ref().map(|(detalle, _)| detalle.read(cx).percha());
        let lineas = div()
            .id("lo-gastado")
            .pulsable(t!("usage.title"))
            .v_flex()
            .px(px(8.))
            .py(px(1.))
            .rounded(px(7.))
            .cursor_pointer()
            .when(percha.is_some(), |lineas| lineas.bg(t.raised()))
            .hover(|lineas| lineas.bg(t.raised()))
            .children(gastos.iter().filter_map(|gasto| gasto::linea(gasto, cx)))
            .on_click(cx.listener(|este, _, window, cx| este.abre_el_gasto(window, cx)));
        colgador(percha, lineas).flex_1().min_w_0()
    }

    fn gastos(&self) -> Vec<gasto::Gasto> {
        let mut suyos: Vec<gasto::Gasto> = self
            .limites
            .iter()
            .filter(|(_, limits)| !limits.is_empty())
            .map(|((ia, account), limits)| gasto::Gasto { ia: *ia, account: account.clone(), limits: limits.clone() })
            .collect();
        let rank = |ia: &Ia| Ia::TODAS.iter().position(|one| one == ia).unwrap_or(usize::MAX);
        suyos.sort_by(|a, b| (rank(&a.ia), a.account.as_deref()).cmp(&(rank(&b.ia), b.account.as_deref())));
        suyos
    }

    fn abre_el_gasto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.gasto.is_some() {
            return self.cierra_el_gasto(window, cx);
        }
        let detalle = cx.new(|cx| gasto::Detalle::nuevo(window, cx));
        let oye = cx.subscribe_in(&detalle, window, |este, _, _: &gasto::CierraGasto, window, cx| {
            este.cierra_el_gasto(window, cx);
        });
        self.gasto = Some((detalle, oye));
        cx.notify();
    }

    fn cierra_el_gasto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((detalle, _)) = self.gasto.take() else { return };
        // Si el teclado ya se ha ido a otra parte, allí se queda.
        if detalle.focus_handle(cx).is_focused(window) {
            self.vuelve(window, cx);
        }
        cx.notify();
    }

    pub(super) fn el_gasto_abierto(&self, cx: &mut Context<Self>) -> Option<Deferred> {
        let (detalle, _) = self.gasto.as_ref()?;
        gasto::Detalle::flota(detalle, self.gastos(), cx)
    }

    // -----------------------------------------------------------------------------------------
    // Lo que sale en la paleta

    pub(super) fn grupos_de_la_paleta(&self, cx: &App) -> Vec<Grupo> {
        let mut hilos: Vec<&HiloGuardado> = self.memoria.hilos.iter().collect();
        hilos.sort_by_key(|hilo| {
            let prisa = match self.estado(hilo.id, cx) {
                Estado::Espera => 0,
                Estado::Lista | Estado::Fallo => 1,
                Estado::Trabaja => 2,
                _ => 3,
            };
            (prisa, std::cmp::Reverse(hilo.cuando))
        });
        let hilos = hilos
            .into_iter()
            .take(60)
            .map(|hilo| {
                let estado = self.estado(hilo.id, cx);
                let palabra = self.palabra(hilo.id, cx);
                Cosa {
                    dibujo: Dibujo::Hebra(estado),
                    nombre: self.titulo(hilo.id, cx),
                    detalle: if palabra.is_empty() {
                        let donde = nombre_de(Copias::proyecto_de(&hilo.proyecto, cx));
                        match Copias::de(&hilo.proyecto, cx) {
                            Some(_) => t!("palette.thread_in_copy", ai = hilo.ia.nombre(), folder = donde),
                            None => t!("palette.thread_in", ai = hilo.ia.nombre(), folder = donde),
                        }
                        .into_owned()
                    } else {
                        t!("palette.thread_status", ai = hilo.ia.nombre(), status = palabra.to_lowercase()).into_owned()
                    },
                    palabras: t!("palette.words.thread"),
                    tecla: "".into(),
                    eleccion: Eleccion::Hilo(hilo.id),
                }
            })
            .collect();
        let proyectos = self
            .memoria
            .proyectos
            .iter()
            .filter(|proyecto| self.memoria.proyecto.as_ref() != Some(proyecto))
            .map(|proyecto| Cosa {
                dibujo: Dibujo::Icono(IconName::Folder),
                nombre: nombre_de(proyecto),
                detalle: proyecto.display().to_string(),
                palabras: t!("palette.words.folder"),
                tecla: "".into(),
                eleccion: Eleccion::Proyecto(proyecto.clone()),
            })
            .collect();
        let (copias, mut mandos) = (las_copias(Copias::todas(cx)), mandos(self.mesa.tapada()));
        // With no new version there is nothing to update to.
        let found = self.memoria.updates.found.is_some();
        mandos.retain(|cosa| found || cosa.eleccion != Eleccion::Mando(Mando::UpdateNow));
        // Sin agentes no hay nada que enseñar.
        let con_agentes = self.quien_tiene_agentes(cx).is_some();
        mandos.retain(|cosa| con_agentes || cosa.eleccion != Eleccion::Mando(Mando::Esquema));
        let threads = (t!("palette.threads"), hilos);
        let (copies, actions) = ((t!("palette.copies"), copias), (t!("palette.actions"), mandos));
        [threads, copies, actions, (t!("palette.folders"), proyectos)]
            .into_iter()
            .filter(|(_, cosas): &(_, Vec<Cosa>)| !cosas.is_empty())
            .map(|(nombre, cosas)| Grupo { nombre, cosas })
            .collect()
    }
}

/// Las que empezaron a la vez van juntas. También salen las que se han quedado sin chat.
fn las_copias(todas: &[Copia]) -> Vec<Cosa> {
    let mut encargos: Vec<Vec<&Copia>> = vec![];
    for copia in todas.iter().rev() {
        match encargos.iter_mut().find(|suyas| suyas[0].encargo == copia.encargo) {
            Some(suyas) => suyas.insert(0, copia),
            None => encargos.push(vec![copia]),
        }
    }
    encargos
        .into_iter()
        .map(|suyas| {
            let de: Vec<&str> = suyas.iter().map(|copia| copia.de.as_str()).collect();
            let one = suyas.len() == 1;
            let folder = nombre_de(&suyas[0].proyecto);
            let title = &suyas[0].titulo;
            let nombre = match title.is_empty() {
                true if one => t!("palette.view_copy", name = folder),
                true => t!("palette.compare_copies", name = folder),
                false if one => t!("palette.view_copy_titled", title = title),
                false => t!("palette.compare_copies_titled", title = title),
            };
            Cosa {
                dibujo: Dibujo::Icono(IconName::GitCompareArrows),
                nombre: nombre.into_owned(),
                detalle: t!("palette.copies_in", ais = de.join(", "), folder = folder).into_owned(),
                palabras: t!("palette.words.copies"),
                tecla: "".into(),
                eleccion: Eleccion::Comparar(suyas[0].encargo),
            }
        })
        .collect()
}

/// Lo que se le puede pedir a kiri. En el principio no se ofrece quitar un hueco ni partirlo: ninguno está a la vista.
fn mandos(en_el_principio: bool) -> Vec<Cosa> {
    // `key` is where its name and the other words it is found by are, in `locales/`.
    let mando = |icono: IconName, key: &str, tecla: Cow<'static, str>, mando: Mando| Cosa {
        dibujo: Dibujo::Icono(icono),
        nombre: t!(format!("palette.command.{key}.name")).into_owned(),
        detalle: String::new(),
        palabras: t!(format!("palette.command.{key}.words")).into_owned().into(),
        tecla,
        eleccion: Eleccion::Mando(mando),
    };
    let shift = |letter: &str| t!("palette.shift_key", letter = letter);
    let none = || Cow::Borrowed("");
    let mut mandos = vec![
        mando(IconName::House, "home", t!("palette.home_key"), Mando::Principio),
        mando(IconName::SquarePen, "new_thread", "Ctrl N".into(), Mando::HiloNuevo),
        mando(IconName::SquareTerminal, "new_terminal", shift("T"), Mando::TerminalNuevo),
        mando(IconName::TextSearch, "search_files", shift("F"), Mando::Buscar),
        mando(IconName::GitCompareArrows, "changes", shift("G"), Mando::Cambios),
        mando(IconName::Clapperboard, "studio", shift("M"), Mando::Studio),
        mando(IconName::Workflow, "diagram", shift("E"), Mando::Esquema),
        mando(IconName::FolderPlus, "other_folder", none(), Mando::OtraCarpeta),
        mando(IconName::Bot, "ais", none(), Mando::TusIas),
        mando(IconName::KeyRound, "keys", none(), Mando::Claves),
        mando(IconName::Sparkles, "helper", none(), Mando::Ayuda),
        mando(IconName::Bot, "crew", none(), Mando::Crew),
        mando(IconName::SlidersHorizontal, "setup", none(), Mando::TuSistema),
        mando(IconName::Smartphone, "phone", none(), Mando::Movil),
        mando(IconName::PanelLeft, "sidebar", "Ctrl B".into(), Mando::Lateral),
        mando(IconName::Columns2, "split", none(), Mando::Split),
        mando(IconName::X, "close_panel", "Ctrl W".into(), Mando::CierraHueco),
        mando(IconName::MoonStar, "theme_atlantic", none(), Mando::ThemeAtlantic),
        mando(IconName::Moon, "theme_black", none(), Mando::TemaNegro),
        mando(IconName::Sun, "theme_white", none(), Mando::TemaBlanco),
        mando(IconName::Monitor, "theme_system", none(), Mando::TemaSistema),
        mando(IconName::Layers, "finish_silk", none(), Mando::FinishSilk),
        mando(IconName::Layers, "finish_grain", none(), Mando::FinishGrain),
        mando(IconName::Layers, "finish_clean", none(), Mando::FinishClean),
        mando(IconName::AArrowUp, "text_size", "Ctrl +/−".into(), Mando::TextSize),
        mando(IconName::Eye, "focus_view", none(), Mando::FocusView),
        mando(IconName::Download, "update_now", none(), Mando::UpdateNow),
        mando(IconName::RefreshCw, "update_look", none(), Mando::LookForUpdates),
        mando(IconName::Bell, "update_tell", none(), Mando::Updates(Mode::Tell)),
        mando(IconName::Download, "update_itself", none(), Mando::Updates(Mode::Itself)),
        mando(IconName::BellOff, "update_never", none(), Mando::Updates(Mode::Never)),
    ];
    mandos.retain(|cosa| !en_el_principio || !matches!(cosa.eleccion, Eleccion::Mando(Mando::CierraHueco | Mando::Split)));
    mandos.retain(|cosa| cfg!(feature = "studio") || cosa.eleccion != Eleccion::Mando(Mando::Studio));
    mandos
}

/// Groups and orders threads matching `belongs`, newest first, with delegated crew chats tucked under their caller.
pub(super) fn group_threads_for_project<'a>(
    threads: &'a [HiloGuardado],
    belongs: impl Fn(&Path) -> bool,
) -> Vec<&'a HiloGuardado> {
    let mut hilos: Vec<&HiloGuardado> = threads.iter().filter(|hilo| belongs(&hilo.proyecto)).collect();
    hilos.sort_by_key(|hilo| std::cmp::Reverse((hilo.cuando, hilo.id)));
    let hung: Vec<_> = hilos.iter().map(|hilo| (hilo.id, hilo.crew.as_ref().map(|hang| hang.of))).collect();
    let order = crate::crew::under_their_callers(&hung);
    hilos.sort_by_key(|hilo| order.iter().position(|id| *id == hilo.id));
    hilos
}

#[cfg(test)]
mod pruebas {
    use super::{group_threads_for_project, las_copias, mandos};
    use crate::copias::Copia;
    use crate::copias::pruebas::de_mentira;
    use crate::paleta::{Eleccion, Mando};

    #[test]
    fn las_copias_salen_por_encargos_y_lo_ultimo_delante() {
        let sin_titulo = Copia { titulo: String::new(), ..de_mentira("Claude", 2) };
        let salen = las_copias(&[de_mentira("Claude", 1), de_mentira("Pi", 1), sin_titulo]);
        let dicen: Vec<_> = salen.iter().map(|cosa| (cosa.nombre.as_str(), cosa.detalle.as_str())).collect();
        assert_eq!(
            dicen,
            [("See the copy of pan", "Claude in pan"), ("Compare the copies of \"La carta de otoño\"", "Claude, Pi in pan")]
        );
        assert!(salen[0].eleccion == Eleccion::Comparar(2) && salen[1].se_busca_con("compare"));
    }

    #[test]
    fn el_principio_se_encuentra_se_llame_como_se_llame() {
        for pide in ["start", "back", "beginning", "house", "logo"] {
            let hallado = mandos(false)
                .iter()
                .any(|cosa| cosa.eleccion == Eleccion::Mando(Mando::Principio) && cosa.se_busca_con(pide));
            assert!(hallado, "{pide}");
        }
    }

    #[test]
    fn the_writing_help_is_found_by_what_it_does() {
        let found = |asked: &str| {
            mandos(false).into_iter().filter(|cosa| cosa.se_busca_con(asked)).map(|cosa| cosa.eleccion).collect::<Vec<_>>()
        };
        for asked in [
            "helper", "tidy", "improve", "enhance", "prompt", "suggest", "next message", "titles", "catch up", "ordenar",
            "mejorar", "writing help",
        ] {
            assert!(found(asked).contains(&Eleccion::Mando(Mando::Ayuda)), "{asked}");
        }
        assert!(!found("helper").contains(&Eleccion::Mando(Mando::Principio)));
    }

    #[test]
    fn the_studio_is_offered_only_in_a_build_with_it() {
        let offers = mandos(false).iter().any(|cosa| cosa.eleccion == Eleccion::Mando(Mando::Studio));
        assert_eq!(offers, cfg!(feature = "studio"));
    }

    #[test]
    fn en_el_principio_no_se_ofrece_quitar_lo_que_no_se_ve() {
        let offered = |on_the_start, asked| mandos(on_the_start).iter().any(|cosa| cosa.eleccion == Eleccion::Mando(asked));
        for asked in [Mando::CierraHueco, Mando::Split] {
            assert!(offered(false, asked) && !offered(true, asked));
        }
    }

    #[test]
    fn project_grouping_filters_and_orders_newest_first() {
        let mk = |id: u64, proj: &str, when: u64| -> crate::guardado::HiloGuardado {
            serde_json::from_value(serde_json::json!({
                "id": id,
                "ia": "Claude",
                "proyecto": proj,
                "titulo": format!("t{id}"),
                "modo": "",
                "cuando": when
            }))
            .unwrap()
        };
        let threads = vec![
            mk(1, "C:\\alpha", 10),
            mk(2, "C:\\beta", 50),
            mk(3, "C:\\alpha", 30),
            mk(4, "C:\\alpha", 20),
        ];
        let grouped = group_threads_for_project(&threads, |p| p == std::path::Path::new("C:\\alpha"));
        let ids: Vec<u64> = grouped.iter().map(|h| h.id).collect();
        assert_eq!(ids, vec![3, 4, 1]);
    }
}
