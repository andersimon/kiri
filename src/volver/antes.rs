//! Lo que se habló antes de lo que se ve. Puede estar más arriba en el mismo archivo, que no se trae entero porque los
//! hay de un giga, o en el de la conversación que había antes de empezar de nuevo.

use std::fs::File;
use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};

use super::Tramo;
use crate::charla::{Charla, Pieza};
use crate::historial::{self, Pasado};
use crate::motor::Suceso;

/// Dónde está el archivo de cada conversación.
pub type Donde<'a> = &'a dyn Fn(&str) -> Option<PathBuf>;

/// Lo que queda por traer, de lo más viejo a lo más nuevo: de la última conversación, solo lo que hay por encima de
/// ese byte. Sin byte, entera.
#[derive(Debug, Clone, PartialEq)]
pub struct Arriba {
    tramos: Vec<Tramo>,
    byte: Option<u64>,
}

#[derive(Debug, Default)]
pub struct Traido {
    pub piezas: Vec<Pieza>,
    /// En qué byte de la última conversación empieza lo suyo, y cuántas piezas hay delante que son de otra.
    pub desde: u64,
    pub delante: usize,
    pub arriba: Option<Arriba>,
}

impl Arriba {
    /// Por encima de ese byte de una conversación y, más atrás, las de antes. Nada, si no queda nada.
    pub fn de(antes: &[Tramo], sesion: &str, byte: u64) -> Option<Self> {
        let mut tramos = antes.to_vec();
        if byte > 0 {
            tramos.push(Tramo::entero(sesion));
        }
        (!tramos.is_empty()).then_some(Self { tramos, byte: (byte > 0).then_some(byte) })
    }

    /// The last of them, the one of now, repeats another up to that message.
    pub fn showing_from(mut self, from: Option<&str>) -> Self {
        if self.byte.is_some()
            && let Some(last) = self.tramos.last_mut()
        {
            last.shown_from = from.map(Into::into);
        }
        self
    }

    /// Es de la conversación de ahora, y no de una de antes.
    pub fn es_de(&self, sesion: &str) -> bool {
        self.byte.is_some() && self.tramos.last().is_some_and(|tramo| tramo.sesion == sesion)
    }
}

#[cfg(test)]
/// Lo último de una conversación, y de las de antes mientras quepa. `hasta` es el mensaje desde el que ya no se enseña.
pub fn el_final(donde: Donde, antes: &[Tramo], sesion: &str, hasta: Option<&str>) -> Traido {
    el_final_desde(donde, antes, sesion, hasta, None)
}

/// The same, when the one of now repeats another up to the message `from`.
pub fn el_final_desde(donde: Donde, antes: &[Tramo], sesion: &str, hasta: Option<&str>, from: Option<&str>) -> Traido {
    let ultima = Tramo { hasta: hasta.map(Into::into), ..Tramo::entero(sesion) };
    let byte = fin_de(donde, &ultima).unwrap_or_default();
    let Some(arriba) = Arriba::de(antes, sesion, byte) else { return Traido::default() };
    let traido = trae(donde, arriba.showing_from(from), historial::COLA_CHARLA);
    if byte > 0 {
        return traido;
    }
    // De la de ahora no hay nada: todo es de las de antes.
    Traido { desde: 0, delante: traido.piezas.len(), ..traido }
}

/// El siguiente trozo hacia arriba.
pub fn trae(donde: Donde, arriba: Arriba, tope: u64) -> Traido {
    let Arriba { mut tramos, mut byte } = arriba;
    // De lo más nuevo a lo más viejo.
    let (mut partes, mut cabe, mut desde): (Vec<Vec<Pasado>>, _, _) = (vec![], tope, 0);
    let mut queda = false;
    while let Some(tramo) = tramos.last().filter(|_| !queda) {
        let entera = byte.is_none();
        let fin = byte.take().or_else(|| fin_de(donde, tramo)).unwrap_or_default();
        // La que sigue tras un resumen repite lo último que se dijo antes de él.
        let sigue_a = tramos.len().checked_sub(2).map(|anterior| &tramos[anterior]).filter(|anterior| anterior.sigue);
        let ya_esta = sigue_a.is_some_and(|anterior| donde(&anterior.sesion).is_some_and(|ruta| ruta.exists()));
        // Nothing above that is read: it is in the one before.
        let floor = tramo.shown_from.as_deref().and_then(|number| end_of(&donde(&tramo.sesion)?, number)).unwrap_or(0);
        let fin = fin.max(floor);
        let (empieza, mut pasado) = parte(donde, &tramo.sesion, floor, cabe, fin, ya_esta);
        // Entre una conversación y la que empezó de cero va su raya; la que sigue tras un resumen ya trae la suya.
        // One of which nothing is shown, being all in the one before, has its line all the same.
        if entera && !tramo.sigue && (!pasado.is_empty() || floor > 0) {
            let between = tramo.refreshed.clone().map_or(Suceso::DeNuevo, Suceso::Refreshed);
            pasado.push(Pasado::Suceso(between));
        }
        if partes.is_empty() {
            desde = empieza;
        }
        partes.push(pasado);
        cabe = cabe.saturating_sub(fin - empieza);
        if empieza > floor {
            byte = Some(empieza);
        } else {
            tramos.pop();
        }
        // Un trozo sin nada que leer no es un trozo: se sigue subiendo.
        if empieza > floor || cabe == 0 {
            queda = partes.iter().any(|parte| !parte.is_empty());
            cabe = tope;
        }
    }
    let mut charla = Charla::default();
    let mut delante = 0;
    for (ix, parte) in partes.into_iter().enumerate().rev() {
        if ix == 0 {
            delante = charla.piezas.len();
        }
        historial::keep_images(&parte);
        charla.sigue_con(parte);
    }
    charla.cierra();
    let arriba = (!tramos.is_empty()).then_some(Arriba { tramos, byte });
    Traido { piezas: charla.piezas, desde, delante, arriba }
}

/// Lo que cabe por encima de ese byte, y dónde empieza. Si ahí hay una sola línea enorme, se coge más.
fn parte(donde: Donde, sesion: &str, floor: u64, mut cabe: u64, fin: u64, ya_esta: bool) -> (u64, Vec<Pasado>) {
    let Some(ruta) = donde(sesion).filter(|_| fin > floor) else { return (floor, vec![]) };
    loop {
        let from = fin.saturating_sub(cabe).max(floor);
        let Some(parte) = historial::parte(&ruta, from, fin, ya_esta) else { return (floor, vec![]) };
        if parte.desde < fin || from == floor {
            return (if from == floor { floor } else { parte.desde }, parte.pasado);
        }
        cabe *= 2;
    }
}

/// The line of that message, and where it ends. In a conversation cut from another, Claude gives its messages numbers
/// of their own and writes down beside each the one it had (seen in 2.1.355); before, it left them the same.
fn line_of(ruta: &Path, number: &str) -> Option<(Vec<u8>, u64)> {
    let start = byte_de(ruta, number).or_else(|| byte_with(ruta, &["\"forkedFrom\":{", &format!("\"messageUuid\":\"{number}\"")]))?;
    let mut file = BufReader::new(File::open(ruta).ok()?);
    std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(start)).ok()?;
    let mut line = vec![];
    let end = start + file.read_until(b'\n', &mut line).ok()? as u64;
    Some((line, end))
}

/// Where the line of that message ends.
fn end_of(ruta: &Path, number: &str) -> Option<u64> {
    line_of(ruta, number).map(|(_, end)| end)
}

/// The number a message has in that file, said by the one it had where it was cut from. What is cut from this one
/// will be told by it.
pub fn own_number(ruta: &Path, number: &str) -> Option<String> {
    let line: serde_json::Value = serde_json::from_slice(&line_of(ruta, number)?.0).ok()?;
    line["uuid"].as_str().map(Into::into)
}

/// Whether that message is in the part that is not shown, being in the one before.
pub fn repeated(ruta: &Path, shown_from: Option<&str>, number: &str) -> bool {
    let Some(end) = shown_from.and_then(|from| end_of(ruta, from)) else { return false };
    byte_de(ruta, number).is_some_and(|at| at < end)
}

/// Hasta qué byte cuenta: hasta ese mensaje o, sin ninguno, entera.
fn fin_de(donde: Donde, tramo: &Tramo) -> Option<u64> {
    let ruta = donde(&tramo.sesion)?;
    let hasta = tramo.hasta.as_deref().and_then(|numero| byte_de(&ruta, numero));
    hasta.or_else(|| Some(std::fs::metadata(&ruta).ok()?.len()))
}

/// En qué byte empieza la línea con ese número.
fn byte_de(ruta: &Path, numero: &str) -> Option<u64> {
    byte_with(ruta, &[&format!("\"uuid\":\"{numero}\"")])
}

/// Where the first line that has all of that starts.
fn byte_with(ruta: &Path, all: &[&str]) -> Option<u64> {
    let mut archivo = BufReader::with_capacity(1 << 20, File::open(ruta).ok()?);
    let (mut byte, mut linea) = (0, vec![]);
    while archivo.read_until(b'\n', &mut linea).ok()? > 0 {
        let text = String::from_utf8_lossy(&linea);
        if all.iter().all(|one| text.contains(one)) {
            return Some(byte);
        }
        byte += linea.len() as u64;
        linea.clear();
    }
    None
}

#[cfg(test)]
pub mod pruebas {
    use serde_json::{Value, json};

    use super::*;

    /// Unas conversaciones de usar y tirar.
    pub struct Casa(PathBuf);

    impl Casa {
        pub fn nueva(nombre: &str) -> Self {
            let sitio = std::env::temp_dir().join(format!("kiri-volver-{nombre}-{}", std::process::id()));
            std::fs::create_dir_all(&sitio).unwrap();
            Self(sitio)
        }

        pub fn sitio(&self) -> &Path {
            &self.0
        }

        pub fn escribe(&self, sesion: &str, filas: &[Value]) -> PathBuf {
            let ruta = self.0.join(format!("{sesion}.jsonl"));
            std::fs::write(&ruta, filas.iter().map(|fila| format!("{fila}\n")).collect::<String>()).unwrap();
            ruta
        }

        fn donde(&self) -> impl Fn(&str) -> Option<PathBuf> {
            let sitio = self.0.clone();
            move |sesion| Some(sitio.join(format!("{sesion}.jsonl")))
        }
    }

    impl Drop for Casa {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    pub fn tu(numero: &str, dicho: &str) -> Value {
        json!({"type": "user", "uuid": numero, "message": {"role": "user", "content": dicho}})
    }

    fn vaciada() -> Value {
        json!({"type": "user", "message": {"content": "<command-name>/clear</command-name>"}})
    }

    fn resumida(numero: &str) -> Value {
        json!({"type": "system", "subtype": "compact_boundary", "uuid": numero})
    }

    /// Lo dicho y las rayas, en corto.
    fn se_ve(piezas: &[Pieza]) -> String {
        let corto = |pieza: &Pieza| match pieza {
            Pieza::Persona { texto, .. } => texto.clone(),
            Pieza::DeNuevo => "|".into(),
            Pieza::Resumido(_) => "~".into(),
            otra => format!("{otra:?}"),
        };
        piezas.iter().map(corto).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn se_ve_todo_lo_de_antes_aunque_se_haya_empezado_de_nuevo_dos_veces() {
        let casa = Casa::nueva("tres");
        casa.escribe("a", &[tu("1", "uno")]);
        casa.escribe("b", &[vaciada(), tu("2", "dos")]);
        casa.escribe("c", &[tu("3", "tres"), tu("4", "cuatro")]);
        let donde = casa.donde();
        let final_ = |antes: &[&str], sesion: &str, hasta: Option<&str>| {
            el_final(&donde, &antes.iter().map(|una| Tramo::entero(una)).collect::<Vec<_>>(), sesion, hasta)
        };
        let traido = final_(&["a", "b"], "c", None);
        assert_eq!(se_ve(&traido.piezas), "uno | dos | tres cuatro");
        assert_eq!((traido.desde, traido.delante, traido.arriba), (0, 4, None));
        // Vuelto a un mensaje, lo que venía después no se enseña.
        assert_eq!(se_ve(&final_(&["a", "b"], "c", Some("4")).piezas), "uno | dos | tres");
        // Si una ya no está, las demás sí.
        assert_eq!(se_ve(&final_(&["a", "no está"], "c", None).piezas), "uno | tres cuatro");
        assert_eq!(se_ve(&final_(&[], "no está", None).piezas), "");
        // Recién vaciada, lo que se ve es todo de la de antes.
        let traido = final_(&["a"], "aún no está", None);
        assert_eq!((se_ve(&traido.piezas).as_str(), traido.delante), ("uno |", 2));
    }

    #[test]
    fn after_going_back_the_one_cut_from_it_does_not_repeat_it() {
        let casa = Casa::nueva("back");
        casa.escribe("old", &[tu("1", "one"), tu("2", "two")]);
        casa.escribe("fresh", &[tu("3", "three")]);
        // The one cut from the old one holds its messages again, and then what is said from then on.
        let cut = casa.escribe("cut", &[tu("1", "one"), tu("2", "two"), tu("4", "four"), tu("5", "five")]);
        let line = |back| crate::handoff::Line { n: 1, back, ..Default::default() };
        let antes = [
            Tramo { refreshed: Some(line(None)), ..Tramo::entero("old") },
            Tramo { refreshed: Some(line(Some(false))), ..Tramo::entero("fresh") },
        ];
        let seen = |traido: &Traido| {
            let said = |piece: &Pieza| match piece {
                Pieza::Refreshed(line) => if line.back.is_some() { "<".into() } else { "|".into() },
                other => se_ve(std::slice::from_ref(other)),
            };
            traido.piezas.iter().map(said).collect::<Vec<_>>().join(" ")
        };
        let traido = el_final_desde(&casa.donde(), &antes, "cut", None, Some("2"));
        assert_eq!(seen(&traido), "one two | three < four five");
        assert_eq!(traido.delante, 5);
        // Before anything is said after going back, the old one is still the one of now.
        let traido = el_final_desde(&casa.donde(), &antes, "old", None, Some("2"));
        assert_eq!(seen(&traido), "one two | three <");
        // And once it is left behind it keeps being shown from there.
        let later = [antes[0].clone(), antes[1].clone(), Tramo { shown_from: Some("2".into()), ..Tramo::entero("cut") }];
        assert_eq!(seen(&el_final(&casa.donde(), &later, "none yet", None)), "one two | three < four five |");
        // Started from nothing before anything was said after going back.
        casa.escribe("new", &[tu("6", "six")]);
        let emptied = [antes[0].clone(), antes[1].clone(), Tramo { shown_from: Some("2".into()), ..Tramo::entero("old") }];
        assert_eq!(seen(&el_final(&casa.donde(), &emptied, "new", None)), "one two | three < | six");
        assert!(repeated(&cut, Some("2"), "1") && repeated(&cut, Some("2"), "2"));
        assert!(!repeated(&cut, Some("2"), "4") && !repeated(&cut, None, "1") && !repeated(&cut, Some("9"), "1"));
    }

    /// As Claude 2.1.355 writes them: the messages of the one that is cut have other numbers.
    #[test]
    fn one_cut_with_numbers_of_its_own_does_not_repeat_the_other_either() {
        let copied = |number: &str, was: &str, said: &str| {
            let mut line = tu(number, said);
            line["forkedFrom"] = json!({"sessionId": "old", "messageUuid": was});
            line
        };
        let casa = Casa::nueva("renumbered");
        casa.escribe("old", &[tu("1", "one"), tu("2", "two")]);
        let cut = casa.escribe("cut", &[copied("a", "1", "one"), copied("b", "2", "two"), tu("c", "four")]);
        let antes = [Tramo::entero("old")];
        assert_eq!(se_ve(&el_final_desde(&casa.donde(), &antes, "cut", None, Some("2")).piezas), "one two | four");
        assert!(repeated(&cut, Some("2"), "a") && repeated(&cut, Some("2"), "b") && !repeated(&cut, Some("2"), "c"));
        // Cut once more, its messages say the numbers they had in this one, and not in the first.
        let own = own_number(&cut, "2").unwrap();
        assert_eq!((own.as_str(), own_number(&cut, "b").as_deref(), own_number(&cut, "9")), ("b", Some("b"), None));
        casa.escribe("again", &[copied("x", "a", "one"), copied("y", "b", "two"), copied("z", "c", "four"), tu("w", "five")]);
        let traido = el_final_desde(&casa.donde(), &antes, "again", None, Some(&own));
        assert_eq!(se_ve(&traido.piezas), "one two | four five");
    }

    #[test]
    fn la_que_sigue_a_un_resumen_se_une_con_la_de_antes_por_ahi() {
        let casa = Casa::nueva("resumen");
        casa.escribe("a", &[tu("1", "uno"), resumida("r"), tu("2", "dos"), tu("3", "no")]);
        // La nueva solo se lleva desde el resumen.
        casa.escribe("b", &[resumida("r"), tu("2", "dos"), tu("4", "cuatro")]);
        let antes = [Tramo { hasta: Some("r".into()), sigue: true, ..Tramo::entero("a") }];
        assert_eq!(se_ve(&el_final(&casa.donde(), &antes, "b", None).piezas), "uno ~ dos cuatro");
        // Con el resumen se queda también lo último que se dijo, y la nueva lo trae otra vez detrás de la raya.
        let guarda = json!({"type": "system", "subtype": "compact_boundary", "uuid": "r",
            "compactMetadata": {"preservedMessages": {"uuids": ["1"], "allUuids": ["1"]}}});
        casa.escribe("b", &[guarda, tu("1", "uno"), tu("2", "dos"), tu("4", "cuatro")]);
        assert_eq!(se_ve(&el_final(&casa.donde(), &antes, "b", None).piezas), "uno ~ dos cuatro");
        // Si lo de antes no se sabe dónde está, eso es lo único que queda de ello.
        assert_eq!(se_ve(&el_final(&casa.donde(), &[], "b", None).piezas), "~ uno dos cuatro");
    }

    #[test]
    fn lo_que_no_cabe_se_trae_despues_por_trozos_y_sin_dejarse_nada() {
        let casa = Casa::nueva("trozos");
        casa.escribe("a", &[tu("0", "cero")]);
        let filas: Vec<Value> = (1..=9).map(|n| tu(&n.to_string(), &format!("m{n}"))).collect();
        casa.escribe("b", &filas);
        let una = format!("{}\n", filas[0]).len() as u64;
        // Que el corte caiga en mitad de una línea no se nota.
        for (tope, espera) in [(una * 4, ["m6 m7 m8 m9", "m2 m3 m4 m5", "cero | m1"]), (una * 4 + 9, ["m6 m7 m8 m9", "m2 m3 m4 m5", "cero | m1"])] {
            let mut arriba = Arriba::de(&[Tramo::entero("a")], "b", una * 9);
            let mut trozos = vec![];
            while let Some(queda) = arriba {
                let traido = trae(&casa.donde(), queda, tope);
                trozos.push(se_ve(&traido.piezas));
                arriba = traido.arriba;
                assert!(trozos.len() < 9, "{trozos:?}");
            }
            assert_eq!(trozos, espera);
        }
    }

    #[test]
    fn una_linea_mas_grande_que_el_trozo_no_lo_atasca() {
        let casa = Casa::nueva("enorme");
        let enorme = json!({"type": "otra cosa", "nada": "x".repeat(5_000)});
        let ruta = casa.escribe("a", &[tu("1", "uno"), enorme, tu("2", "dos")]);
        let largo = std::fs::metadata(ruta).unwrap().len();
        let traido = trae(&casa.donde(), Arriba::de(&[], "a", largo).unwrap(), 200);
        assert_eq!(se_ve(&traido.piezas), "dos");
        let traido = trae(&casa.donde(), traido.arriba.unwrap(), 200);
        assert_eq!((se_ve(&traido.piezas).as_str(), traido.arriba), ("uno", None));
    }
}
