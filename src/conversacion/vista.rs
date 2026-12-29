//! Lo que enseña la tarjeta de un permiso: entero, y sin disfraces.
//!
//! Se prepara una vez, al llegar la pregunta: comparar un archivo con el disco o recorrer miles de
//! líneas no es cosa de cada pintada.

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;

use gpui_kit::SharedString;
use rust_i18n::t;
use serde_json::Value;

use crate::motor::herramienta::{self, Cambio, Clase, Como, Signo, a_la_vista, recorta};
use crate::motor::{Permiso, texto};
use crate::piezas::ruta_corta;

#[derive(Debug, PartialEq)]
pub struct Vista {
    pub titulo: String,
    /// Lo que dice la propia IA de para qué lo quiere.
    pub explica: Vec<String>,
    /// Lo que hay que saber antes de decir que sí.
    pub avisos: Vec<String>,
    /// Si es un solo archivo. Si son varios, cada uno va delante de sus líneas.
    pub archivo: Option<Archivo>,
    pub cuerpo: Cuerpo,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Archivo {
    pub ruta: String,
    pub dicho: Option<Cow<'static, str>>,
    pub cuenta: (usize, usize),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Cuerpo {
    Nada,
    Texto(SharedString),
    Lineas(Arc<Lineas>),
}

#[derive(Debug, Default, PartialEq)]
pub struct Lineas {
    pub filas: Vec<Fila>,
    /// Todas seguidas, como se copian, y en qué byte empieza cada una.
    pub texto: SharedString,
    pub desde: Vec<usize>,
    /// Cuál es la más larga: da el ancho de todas.
    pub mas_larga: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Fila {
    Archivo(Archivo),
    Linea(Signo, SharedString),
}

/// Una línea más larga que esto sigue en la fila de abajo: un archivo entero en una sola línea
/// atascaría la ventana, y cortarlo sería esconderlo.
const LETRAS_POR_FILA: usize = 500;
/// Un texto más largo que esto se enseña por líneas, para pintar solo las que se ven.
const TEXTO_LARGO: usize = 12_000;
const EXPLICACION_LARGA: usize = 240;

/// Las líneas de un cuerpo, mientras se juntan.
#[derive(Default)]
struct Junta {
    lineas: Lineas,
    texto: String,
}

impl Junta {
    fn fila(&mut self, fila: Fila, sigue_la_de_antes: bool) {
        if !self.lineas.filas.is_empty() && !sigue_la_de_antes {
            self.texto.push('\n');
        }
        self.lineas.desde.push(self.texto.len());
        self.texto.push_str(match &fila {
            Fila::Archivo(archivo) => &archivo.ruta,
            Fila::Linea(_, linea) => linea,
        });
        self.lineas.filas.push(fila);
    }

    fn pon(&mut self, signo: Signo, linea: &str) {
        let limpia = a_la_vista(linea).replace('\t', "    ");
        let letras: Vec<char> = limpia.chars().collect();
        if letras.len() <= LETRAS_POR_FILA {
            self.fila(Fila::Linea(signo, limpia.into()), false);
            return;
        }
        for (ix, trozo) in letras.chunks(LETRAS_POR_FILA).enumerate() {
            self.fila(Fila::Linea(signo, trozo.iter().collect::<String>().into()), ix > 0);
        }
    }

    fn cierra(self) -> Cuerpo {
        let largo = |fila: &Fila| match fila {
            Fila::Linea(_, linea) => linea.chars().count(),
            Fila::Archivo(archivo) => archivo.ruta.chars().count() + 30,
        };
        let filas = &self.lineas.filas;
        let mas_larga = (0..filas.len()).max_by_key(|ix| largo(&filas[*ix])).unwrap_or(0);
        if filas.is_empty() {
            return Cuerpo::Nada;
        }
        Cuerpo::Lineas(Arc::new(Lineas { mas_larga, texto: self.texto.into(), ..self.lineas }))
    }
}

fn en_texto(dicho: &str) -> Cuerpo {
    if dicho.trim().is_empty() {
        return Cuerpo::Nada;
    }
    if dicho.len() <= TEXTO_LARGO {
        return Cuerpo::Texto(a_la_vista(dicho).replace('\t', "    ").into());
    }
    let mut lineas = Junta::default();
    dicho.lines().for_each(|linea| lineas.pon(Signo::Igual, linea));
    lineas.cierra()
}

fn en_lineas(cambios: &[Cambio], proyecto: &Path) -> (Option<Archivo>, Cuerpo) {
    let ficha = |cambio: &Cambio| Archivo {
        ruta: a_la_vista(&ruta_corta(&cambio.ruta, proyecto)),
        dicho: cambio.como.dicho(),
        cuenta: cambio.cuenta(),
    };
    let mut lineas = Junta::default();
    for cambio in cambios {
        if cambios.len() > 1 {
            lineas.fila(Fila::Archivo(ficha(cambio)), false);
        }
        cambio.lineas.iter().for_each(|(signo, linea)| lineas.pon(*signo, linea));
    }
    let uno = if let [uno] = cambios { Some(ficha(uno)) } else { None };
    (uno, lineas.cierra())
}

impl Vista {
    pub fn de(ia: &str, permiso: &Permiso, cambios: &[Cambio], proyecto: &Path) -> Self {
        let (nombre, entrada) = (permiso.herramienta.as_str(), &permiso.entrada);
        let clase = herramienta::describe(nombre, entrada).clase;
        let orden = herramienta::orden_entera(nombre, entrada);
        // Una orden o un cambio se enseñan solos, y lo que los acompaña va en frases. De lo demás se
        // enseñan todos los datos.
        let a_su_manera = orden.is_some() || !cambios.is_empty();

        let mut dichos = vec!["archivos"];
        let mut explica = vec![];
        for clave in ["description", "razon"] {
            let dicho = a_la_vista(texto(entrada, clave).trim());
            let cabe = !dicho.contains('\n') && dicho.chars().count() <= EXPLICACION_LARGA;
            // De una herramienta que no se conoce, «description» puede ser un dato y no una explicación.
            if dicho.is_empty() || clase == Clase::Otra || !(cabe || a_su_manera) {
                continue;
            }
            explica.push(recorta(&dicho.replace('\n', " "), EXPLICACION_LARGA));
            dichos.push(clave);
        }

        let mut avisos = permiso.avisos.clone();
        let (archivo, cuerpo) = if let Some(orden) = &orden {
            if orden.trim().is_empty() && avisos.is_empty() {
                avisos.push(t!("card.nothing_to_run").into_owned());
            }
            (None, en_texto(orden))
        } else if !cambios.is_empty() {
            en_lineas(cambios, proyecto)
        } else {
            if clase == Clase::Edicion {
                let ruta = texto(entrada, "file_path");
                let nada = herramienta::entera(entrada, &["archivos", "description", "razon", "file_path"]).is_empty();
                match (nada, ruta.is_empty()) {
                    (true, true) => avisos.push(t!("card.no_files").into_owned()),
                    (true, false) => avisos.push(t!("card.no_diff").into_owned()),
                    _ => {}
                }
            }
            (None, en_texto(&herramienta::entera(entrada, &dichos)))
        };
        if a_su_manera {
            avisos.extend(herramienta::ademas(entrada).iter().map(|aviso| a_la_vista(aviso)));
        }
        Self { titulo: quiere(ia, nombre, clase, entrada, cambios), explica, avisos, archivo, cuerpo }
    }
}

/// What it wants to do, as the card's title.
fn quiere(ia: &str, nombre: &str, clase: Clase, entrada: &Value, cambios: &[Cambio]) -> String {
    let todos = |como| cambios.iter().all(|cambio| cambio.como == como);
    let cuantos = cambios.len();
    match clase {
        Clase::Orden => t!("card.wants_run", ai = ia),
        Clase::Edicion => match cambios {
            [_, _, ..] if todos(Como::Nuevo) => t!("card.wants_create", ai = ia, count = cuantos),
            [_, _, ..] if todos(Como::Borra) => t!("card.wants_delete", ai = ia, count = cuantos),
            [_, _, ..] => t!("card.wants_change", ai = ia, count = cuantos),
            [_] if todos(Como::Nuevo) => t!("card.wants_create_one", ai = ia),
            [_] if todos(Como::Borra) => t!("card.wants_delete_one", ai = ia),
            _ => t!("card.wants_change_one", ai = ia),
        },
        Clase::Lectura => t!("card.wants_read", ai = ia),
        Clase::Busqueda => t!("card.wants_search", ai = ia),
        Clase::Web if nombre == "WebSearch" => t!("card.wants_web_search", ai = ia),
        Clase::Web => t!("card.wants_open", ai = ia),
        Clase::Encargo => t!("card.wants_hand_off", ai = ia),
        _ if nombre == "Skill" => t!("card.wants_skill", ai = ia, skill = recorta(&a_la_vista(texto(entrada, "skill")), 60)),
        _ if nombre.is_empty() => t!("card.wants_permission", ai = ia),
        _ => {
            let herramienta = recorta(&a_la_vista(&herramienta::nombre_de_herramienta(nombre)), 60);
            t!("card.wants_use", ai = ia, tool = herramienta)
        }
    }
    .into_owned()
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::motor::ClasePermiso;
    use serde_json::json;

    fn vista(nombre: &str, entrada: Value, avisos: &[&str]) -> Vista {
        let casa = Path::new(r"C:\casa");
        let permiso = Permiso {
            paso: None,
            id: "1".into(),
            herramienta: nombre.into(),
            opciones: vec![],
            clase: ClasePermiso::Accion,
            de: None,
            avisos: avisos.iter().map(|a| a.to_string()).collect(),
            delicado: false,
            held: false,
            para_contestar: Value::Null,
            entrada,
        };
        let cambios = herramienta::cambios(nombre, &permiso.entrada);
        Vista::de("Claude", &permiso, &cambios, casa)
    }

    fn filas(cuerpo: &Cuerpo) -> Vec<String> {
        let Cuerpo::Lineas(lineas) = cuerpo else { panic!("{cuerpo:?}") };
        lineas
            .filas
            .iter()
            .map(|fila| match fila {
                Fila::Archivo(a) => format!("{} {:?} {:?}", a.ruta, a.dicho, a.cuenta),
                Fila::Linea(signo, linea) => format!("{signo:?} {linea}"),
            })
            .collect()
    }

    #[test]
    fn una_orden_sale_entera_y_con_todo_lo_que_la_acompana() {
        let orden = "npm test\u{202e} && \trm -rf x\n# fin";
        let v = vista("Bash", json!({"command":orden,"description":"Prueba","run_in_background":true}), &["Está fuera."]);
        assert_eq!(v.titulo, "Claude wants to run this");
        assert_eq!(v.explica, ["Prueba"]);
        assert_eq!(v.avisos, ["Está fuera.", "It keeps working in the background."]);
        assert_eq!(v.cuerpo, Cuerpo::Texto("npm test⟨U+202E⟩ &&     rm -rf x\n# fin".into()));
        assert_eq!(vista("Monitor", json!({"command":"tail -f x"}), &[]).cuerpo, Cuerpo::Texto("tail -f x".into()));
        assert_eq!(vista("Bash", json!({"command":null}), &[]).avisos, ["It doesn't say what it wants to run."]);
    }

    #[test]
    fn de_lo_que_no_conoce_sale_todo() {
        let v = vista("mcp__correo__send_mail", json!({"to":"a@b.c","description":"hola","body":"uno\ndos"}), &[]);
        assert_eq!(v.titulo, "Claude wants to use send mail from correo");
        assert!(v.explica.is_empty());
        assert_eq!(v.cuerpo, Cuerpo::Texto("to: a@b.c\ndescription: hola\nbody:\nuno\ndos".into()));
        // La explicación, si es larga, se queda con lo demás en vez de cortarse.
        let larga = "a ".repeat(200);
        let v = vista("Task", json!({"description":larga,"prompt":"Revisa"}), &[]);
        assert_eq!((v.titulo.as_str(), v.explica.len()), ("Claude wants to hand something to an agent", 0));
        let Cuerpo::Texto(dicho) = &v.cuerpo else { panic!() };
        assert!(dicho.contains(larga.trim_end()) && dicho.contains("task: Revisa"), "{dicho}");
        assert_eq!(vista("Read", json!({"file_path":"C:\\casa\\a.txt"}), &[]).cuerpo, Cuerpo::Texto("C:\\casa\\a.txt".into()));
    }

    #[test]
    fn de_varios_archivos_cada_uno_lleva_su_nombre() {
        let v = vista("Edit", json!({"archivos":[
            {"ruta":"C:\\casa\\a.rs","clase":"cambia","parche":"@@ -1 +1 @@\n-1\n+2"},
            {"ruta":"b.rs","clase":"borra","parche":"3\n"}]}), &[]);
        assert_eq!((v.titulo.as_str(), v.archivo.is_none()), ("Claude wants to change 2 files", true));
        assert_eq!(filas(&v.cuerpo), ["a.rs None (1, 1)", "Quita 1", "Pone 2", "b.rs Some(\"Deletes it\") (0, 1)", "Quita 3"]);
        let v = vista("Edit", json!({"archivos":[{"ruta":"b.rs","clase":"borra","parche":"3\n"}]}), &[]);
        assert_eq!(v.titulo, "Claude wants to delete a file");
        assert_eq!(v.archivo, Some(Archivo { ruta: "b.rs".into(), dicho: Some("Deletes it".into()), cuenta: (0, 1) }));
    }

    #[test]
    fn si_no_se_sabe_que_cambia_se_dice() {
        assert_eq!(vista("Edit", json!({"file_path":null,"archivos":[]}), &[]).avisos, ["It doesn't say which files it changes."]);
        assert_eq!(vista("Edit", json!({"file_path":"a.rs"}), &[]).avisos, ["It doesn't show what changes."]);
        // De un cuaderno no se saca la comparación, pero lo que escribe sí se ve.
        let v = vista("NotebookEdit", json!({"notebook_path":"a.ipynb","new_source":"print(1)"}), &[]);
        assert_eq!((v.avisos.len(), v.cuerpo), (0, Cuerpo::Texto("file: a.ipynb\nnew_source: print(1)".into())));
    }

    #[test]
    fn una_linea_enorme_se_parte_y_no_se_corta() {
        let larga = format!("{}fin", " ".repeat(1_200));
        let v = vista("Write", json!({"file_path":"a.json","content":format!("corta\n{larga}")}), &[]);
        let filas = filas(&v.cuerpo);
        assert_eq!(filas.len(), 4);
        assert!(filas[3].ends_with("fin"));
        // Al copiarla sale otra vez en una sola línea.
        let Cuerpo::Lineas(lineas) = &v.cuerpo else { panic!() };
        assert_eq!(lineas.texto, format!("corta\n{larga}"));
        assert_eq!(lineas.desde, [0, 6, 506, 1_006]);
        let muchas = "línea\n".repeat(4_000);
        let v = vista("Bash", json!({"command":muchas}), &[]);
        let Cuerpo::Lineas(lineas) = &v.cuerpo else { panic!() };
        assert_eq!(lineas.filas.len(), 4_000);
    }
}
