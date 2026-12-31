//! Lo que va a pasar al volver y, si la persona dice que sí, hacerlo: primero una copia de cómo está todo, luego vuelven
//! los archivos y al final se mira en el disco que de verdad han vuelto. Los de Claude los devuelve él. Los de las demás,
//! kiri, con lo que ha ido apuntando (`diario.rs`).

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use rust_i18n::t;
use super::copia::{self, Copia, behind_a_link, real_place};
use super::programa::{AQuien, NoVuelve};
use super::punto::{Tocado, mismo, sin_vuelta};
use crate::motor::herramienta::{Cambio, Como, Signo, compara, resume};

/// Las líneas que se dejan sin cambiar alrededor de cada cambio, al enseñarlo.
const ALREDEDOR: usize = 3;
/// De ahí para arriba no se compara línea a línea.
const CABE: usize = 3 << 20;

/// Quién guardó cómo estaban, que es quien los devuelve.
#[derive(Debug, Clone)]
pub enum Quien {
    Claude(AQuien),
    Kiri,
}

/// Un archivo que volvería.
#[derive(Debug, Clone, PartialEq)]
pub struct Archivo {
    pub ruta: PathBuf,
    /// Lo que le pasaría al volver.
    pub cambio: Cambio,
    /// Ha cambiado después de que la IA lo tocara: ese trabajo se perdería.
    pub otra_mano: bool,
    /// Los sitios por los que ha pasado, si lo ha movido: vuelven todos, o ninguno.
    pub con: Vec<PathBuf>,
    /// Se queda porque se queda ese otro.
    pub por: Option<PathBuf>,
    /// Cómo estaba al mirarlo. Si cambia antes de que la persona diga que sí, hay que mirarlo otra vez.
    huella: Option<u64>,
    /// Where it really was then. A link put on the way since makes it another place.
    place: PathBuf,
    /// Cómo tiene que quedar, si se sabe.
    era: Era,
}

#[derive(Debug, Clone, PartialEq)]
enum Era {
    NoSeSabe,
    NoEstaba,
    Estaba(Vec<u8>),
}

impl Archivo {
    /// Lo deja como estaba, con la copia que se guardó entonces.
    fn vuelve(&self) -> Result<(), String> {
        let como = match &self.era {
            Era::Estaba(era) => Some(era.as_slice()),
            Era::NoEstaba => None,
            Era::NoSeSabe => return Ok(()),
        };
        if !self.leads_where_it_did() {
            return Err(t!("undo.changed_meanwhile").into_owned());
        }
        copia::deja(&self.ruta, como).map_err(|error| t!("undo.not_written", path = self.ruta.display(), error = error).into_owned())
    }
}

#[cfg(test)]
impl Archivo {
    pub fn de_mentira(ruta: &str, otra_mano: bool) -> Self {
        let cambio = Cambio { ruta: ruta.into(), como: Como::Cambia, lineas: vec![] };
        let place = real_place(Path::new(ruta));
        Self { ruta: ruta.into(), cambio, otra_mano, con: vec![], por: None, huella: None, place, era: Era::NoSeSabe }
    }
}

impl Archivo {
    fn leads_where_it_did(&self) -> bool {
        mismo(&self.place, &real_place(&self.ruta))
    }
}

fn huella(bytes: &Option<Vec<u8>>) -> Option<u64> {
    bytes.as_ref().map(|bytes| {
        let mut huella = DefaultHasher::new();
        bytes.hash(&mut huella);
        huella.finish()
    })
}

/// Los archivos que volverían, cada uno con sus líneas. `copias` es la carpeta donde Claude guarda cómo estaban. Apart,
/// those behind a link, which stay as they are.
pub fn que_volveria(a_quien: &AQuien, tocados: &[Tocado], copias: &Path) -> Result<(Vec<Archivo>, Vec<PathBuf>), NoVuelve> {
    let rutas = a_quien.que_volveria()?.into_iter();
    let (linked, ours): (Vec<_>, Vec<_>) = rutas.partition(|ruta| behind_a_link(ruta, &a_quien.proyecto));
    let files = ours.into_iter().map(|ruta| mira(ruta, tocados, copias)).collect::<Result<_, _>>()?;
    Ok((files, linked))
}

/// Lo mismo, con las copias de kiri: los que no están ya como entonces. Aparte, todos los que no se sabe cómo estaban, con
/// los que ya venían en `sin_saber` and those behind a link in `project`.
pub fn los_de_kiri(tocados: &[Tocado], sin_saber: &[PathBuf], copias: &Path, project: &Path) -> (Vec<Archivo>, Vec<PathBuf>) {
    let (mut vuelven, mut no, mut marcados) = (vec![], sin_saber.to_vec(), vec![]);
    for tocado in tocados {
        // What is behind a link is not even read. Being in `no`, its other ends stay too.
        if behind_a_link(&tocado.ruta, project) {
            no.push(tocado.ruta.clone());
            continue;
        }
        match mira(tocado.ruta.clone(), tocados, copias) {
            Ok(archivo) if archivo.era == Era::NoSeSabe => no.push(archivo.ruta),
            Ok(archivo) => {
                // También si ya está como entonces: el otro sitio puede llevar dentro lo que alguien cambió en este.
                if archivo.otra_mano {
                    marcados.push(archivo.ruta.clone());
                }
                if !ha_vuelto(&archivo) {
                    vuelven.push(archivo);
                }
            }
            Err(_) => no.push(tocado.ruta.clone()),
        }
    }
    los_movidos_van_juntos(tocados, &marcados, &mut vuelven, &mut no);
    (vuelven, no)
}

/// Quitar un archivo del sitio nuevo sin devolverlo al de antes sería perderlo.
fn los_movidos_van_juntos(tocados: &[Tocado], marcados: &[PathBuf], vuelven: &mut Vec<Archivo>, no: &mut Vec<PathBuf>) {
    let grupos: Vec<Vec<PathBuf>> = vuelven.iter().map(|archivo| por_donde_ha_pasado(&archivo.ruta, tocados)).collect();
    for (archivo, grupo) in vuelven.iter_mut().zip(grupos) {
        archivo.con = grupo;
    }
    let es_de = |ruta: &Path, grupo: &[PathBuf]| grupo.iter().any(|otra| mismo(otra, ruta));
    // De uno que se ha quedado sin sitio y del que no consta nada tampoco se sabe: el que se le parece puede ser lo único que queda.
    let consta = |ruta: &Path| tocados.iter().any(|tocado| mismo(&tocado.ruta, ruta));
    let sin_saber = no.clone();
    let suelto = |archivo: &Archivo| archivo.con.iter().any(|ruta| !consta(ruta) || es_de(ruta, &sin_saber));
    for perdido in vuelven.extract_if(.., |archivo| suelto(archivo)) {
        no.push(perdido.ruta);
    }
    // Donde no hay nada no se pisa nada: lo que se sabe cómo estaba, vuelve.
    for archivo in vuelven.iter_mut().filter(|archivo| archivo.con.is_empty() && archivo.huella.is_none()) {
        archivo.otra_mano = false;
    }
    for archivo in vuelven.iter_mut().filter(|archivo| !archivo.otra_mano) {
        archivo.por = marcados.iter().find(|ruta| es_de(ruta, &archivo.con)).cloned();
        archivo.otra_mano = archivo.por.is_some();
    }
}

/// Los otros sitios de ese archivo. Uno que se le parece cuenta si ya no está: si sigue ahí, solo era una copia.
fn enlaces(tocado: &Tocado) -> impl Iterator<Item = PathBuf> + '_ {
    tocado.con.iter().chain(tocado.parecidos.iter().filter(|ruta| !ruta.exists())).cloned()
}

/// De un sitio a otro, y a otro. Sin él.
fn por_donde_ha_pasado(ruta: &Path, tocados: &[Tocado]) -> Vec<PathBuf> {
    let mut grupo = vec![ruta.to_path_buf()];
    let mut va = 0;
    while va < grupo.len() {
        let suyos = tocados.iter().filter(|tocado| mismo(&tocado.ruta, &grupo[va])).flat_map(enlaces);
        let a_el = tocados.iter().filter(|tocado| enlaces(tocado).any(|con| mismo(&con, &grupo[va]))).map(|tocado| tocado.ruta.clone());
        for otra in suyos.chain(a_el).collect::<Vec<_>>() {
            if !grupo.iter().any(|ya| mismo(ya, &otra)) {
                grupo.push(otra);
            }
        }
        va += 1;
    }
    grupo.remove(0);
    grupo
}

fn mira(ruta: PathBuf, tocados: &[Tocado], copias: &Path) -> Result<Archivo, NoVuelve> {
    let hay = copia::lee(&ruta).map_err(|error| NoVuelve::Falla(t!("undo.not_read", path = ruta.display(), error = error).into_owned()))?;
    let tocado = tocados.iter().find(|uno| mismo(&uno.ruta, &ruta));
    let era = match tocado.map(|uno| &uno.copia) {
        None => Era::NoSeSabe,
        Some(None) => Era::NoEstaba,
        Some(Some(nombre)) => std::fs::read(copias.join(nombre)).map_or(Era::NoSeSabe, Era::Estaba),
    };
    let tarde = tocado.and_then(|uno| uno.cuando).is_some_and(|cuando| cambiado(&ruta) > cuando + 2);
    let otra_mano = tocado.is_some_and(|uno| {
        uno.otra_mano
            || match (&uno.dejo, &hay) {
                (Some(_), Some(hay)) if uno.exacto.as_ref() == Some(hay) => false,
                (Some(_), Some(hay)) if uno.exacto.as_ref().is_some_and(|exacto| no_es_texto(exacto) || no_es_texto(hay)) => true,
                (Some(dejo), Some(hay)) => sin_vuelta(&String::from_utf8_lossy(hay)) != *dejo,
                (None, hay) if uno.borro => hay.is_some(),
                // Lo borró después alguien: no se pisa nada, pero hay que decirlo.
                (_, None) => true,
                // No se sabe cómo lo dejó Claude, pero sí cuándo.
                (None, Some(_)) => tarde,
            }
    });
    let (como, lineas) = que_le_pasa(&hay, &era);
    let cambio = Cambio { ruta: ruta.to_string_lossy().into_owned(), como, lineas };
    let place = real_place(&ruta);
    Ok(Archivo { cambio, otra_mano, con: vec![], por: None, huella: huella(&hay), place, era, ruta })
}

fn no_es_texto(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_err()
}

/// Los segundos desde 1970 en que se escribió por última vez.
fn cambiado(ruta: &Path) -> u64 {
    let cuando = std::fs::metadata(ruta).and_then(|datos| datos.modified()).ok();
    cuando.and_then(|cuando| cuando.duration_since(UNIX_EPOCH).ok()).map_or(0, |hace| hace.as_secs())
}

fn que_le_pasa(hay: &Option<Vec<u8>>, era: &Era) -> (Como, Vec<(Signo, String)>) {
    let texto = |bytes: &Vec<u8>| (bytes.len() <= CABE).then(|| std::str::from_utf8(bytes).ok().map(sin_vuelta))?;
    match (hay, era) {
        (_, Era::NoSeSabe) => (Como::Reescribe, vec![]),
        (hay, Era::NoEstaba) => {
            let hay = hay.as_ref().and_then(texto);
            (Como::Borra, hay.map(|hay| compara(&hay, "")).unwrap_or_default())
        }
        (None, Era::Estaba(era)) => (Como::Nuevo, texto(era).map(|era| compara("", &era)).unwrap_or_default()),
        (Some(hay), Era::Estaba(era)) => match (texto(hay), texto(era)) {
            (Some(hay), Some(era)) => {
                let lineas = resume(compara(&hay, &era), ALREDEDOR);
                (if lineas.is_empty() { Como::SoloFinales } else { Como::Cambia }, lineas)
            }
            _ => (Como::Reescribe, vec![]),
        },
    }
}

/// Lo que ha pasado al volver.
#[derive(Debug, Default, PartialEq)]
pub struct Vuelto {
    pub archivos: Vec<PathBuf>,
    /// Los que tenían que volver y no han vuelto.
    pub no: Vec<PathBuf>,
    pub copia: PathBuf,
}

/// Los devuelve, menos los de `se_quedan`. Si algo falla antes de empezar no se ha tocado nada, y si falla a medias se
/// deja como estaba.
pub fn vuelve(quien: &Quien, vistos: &[Archivo], se_quedan: &[PathBuf], copias: PathBuf) -> Result<Vuelto, String> {
    let en_claro = |no: NoVuelve| match no {
        NoVuelve::SinCopias => t!("undo.copies_gone").into_owned(),
        NoVuelve::Falla(porque) => porque,
    };
    // Claude names all it would put back, also what is behind a link: that is left out here as when it was looked at.
    let (linked, ahora): (Vec<PathBuf>, Vec<PathBuf>) = match quien {
        Quien::Claude(a_quien) => {
            a_quien.que_volveria().map_err(en_claro)?.into_iter().partition(|ruta| behind_a_link(ruta, &a_quien.proyecto))
        }
        Quien::Kiri => (vec![], vistos.iter().map(|visto| visto.ruta.clone()).collect()),
    };
    let los_mismos = ahora.len() == vistos.len() && ahora.iter().all(|ruta| vistos.iter().any(|visto| visto.ruta == *ruta));
    // A link first: what is behind it is not read to compare.
    let sin_cambiar = |visto: &Archivo| visto.leads_where_it_did() && copia::lee(&visto.ruta).is_ok_and(|hay| huella(&hay) == visto.huella);
    if !los_mismos || !vistos.iter().all(sin_cambiar) {
        return Err(t!("undo.changed_meanwhile").into_owned());
    }
    let mut copia = Copia::haz(copias, &ahora)
        .map_err(|error| t!("undo.no_backup", error = error).into_owned())?;
    // Claude los devuelve todos. Si alguno se tiene que quedar se hace aquí, uno a uno, para no tocarlo ni un momento.
    let van: Vec<&Archivo> = vistos.iter().filter(|visto| !se_quedan.contains(&visto.ruta)).collect();
    let a_claude = match quien {
        // It would put back what is behind the link too.
        Quien::Claude(_) if !linked.is_empty() => None,
        Quien::Claude(a_quien) if se_quedan.is_empty() || van.iter().any(|visto| visto.era == Era::NoSeSabe) => Some(a_quien),
        _ => None,
    };
    let hecho = match a_claude {
        Some(a_quien) => a_quien.que_vuelvan().map_err(en_claro),
        None => van.iter().try_for_each(|visto| visto.vuelve()),
    };
    let repone = |rutas: &mut dyn Iterator<Item = &PathBuf>| -> Vec<PathBuf> {
        rutas.filter(|ruta| copia.repone(ruta).is_err()).cloned().collect()
    };
    if let Err(porque) = hecho {
        let mal = repone(&mut ahora.iter());
        let como_queda = if mal.is_empty() { t!("undo.all_as_before").into_owned() } else { donde_esta(&copia) };
        return Err(format!("{porque} {como_queda}"));
    }
    if a_claude.is_some() && !repone(&mut se_quedan.iter()).is_empty() {
        return Err(t!("undo.kept_not_written", saved = donde_esta(&copia)).into_owned());
    }
    let (archivos, no): (Vec<_>, Vec<_>) = van.into_iter().partition(|visto| ha_vuelto(visto));
    let rutas = |vistos: Vec<&Archivo>| vistos.into_iter().map(|visto| visto.ruta.clone()).collect::<Vec<_>>();
    let vuelto = Vuelto { archivos: rutas(archivos), no: rutas(no), copia: copia.carpeta().into() };
    copia
        .han_vuelto(&vuelto.archivos)
        .map_err(|error| t!("undo.no_undo", saved = donde_esta(&copia), error = error).into_owned())?;
    Ok(vuelto)
}

fn donde_esta(copia: &Copia) -> String {
    t!("undo.saved_in", folder = copia.carpeta().display()).into_owned()
}

fn ha_vuelto(visto: &Archivo) -> bool {
    let Ok(hay) = copia::lee(&visto.ruta) else { return false };
    match &visto.era {
        Era::NoEstaba => hay.is_none(),
        Era::Estaba(era) => hay.as_ref() == Some(era),
        Era::NoSeSabe => huella(&hay) != visto.huella,
    }
}

#[cfg(test)]
mod pruebas {
    use super::super::antes::pruebas::Casa;
    use super::*;

    fn tocado(ruta: &Path, copia: Option<&str>, dejo: Option<&str>) -> Tocado {
        Tocado { ruta: ruta.into(), copia: copia.map(Into::into), dejo: dejo.map(Into::into), exacto: None, borro: false, cuando: None, otra_mano: false, con: vec![], parecidos: vec![] }
    }

    #[test]
    fn de_cada_archivo_se_dice_que_le_pasaria_linea_a_linea() {
        let casa = Casa::nueva("mira");
        let pon = |nombre: &str, dice: &str| {
            std::fs::write(casa.sitio().join(nombre), dice).unwrap();
            casa.sitio().join(nombre)
        };
        pon("c@v1", "uno\r\ndos\r\n");
        let mira = |ruta: &Path, copia, dejo| mira(ruta.into(), &[tocado(ruta, copia, dejo)], casa.sitio()).unwrap();
        let carta = pon("carta.md", "uno\nDOS\n");
        let visto = mira(&carta, Some("c@v1"), Some("uno\nDOS\n"));
        assert_eq!((visto.cambio.como, visto.cambio.cuenta(), visto.otra_mano), (Como::Cambia, (1, 1), false));
        assert_eq!(visto.cambio.lineas[1], (Signo::Quita, "DOS".into()));
        // Alguien le ha añadido algo después.
        let carta = pon("carta.md", "uno\nDOS\ny a mano\n");
        assert!(mira(&carta, Some("c@v1"), Some("uno\nDOS\n")).otra_mano);
        // Que Windows le haya puesto sus finales de línea no es que lo haya tocado nadie.
        let carta = pon("carta.md", "uno\r\nDOS\r\n");
        assert!(!mira(&carta, Some("c@v1"), Some("uno\nDOS\n")).otra_mano);
        let nuevo = pon("nuevo.rs", "a\nb\n");
        assert_eq!(mira(&nuevo, None, Some("a\nb\n")).cambio.como, Como::Borra);
        assert_eq!(mira(&nuevo, None, Some("a\nb\n")).cambio.cuenta(), (0, 2));
        let borrado = casa.sitio().join("ya no está.md");
        let visto = mira(&borrado, Some("c@v1"), Some("x"));
        assert_eq!((visto.cambio.como, visto.cambio.cuenta(), visto.otra_mano), (Como::Nuevo, (2, 0), true));
        // Sin saber cómo estaba se dice que vuelve, y ya está.
        assert_eq!(mira(&nuevo, Some("no está"), None).cambio.como, Como::Reescribe);
    }

    #[test]
    fn con_las_copias_de_kiri_vuelven_los_suyos_y_lo_del_otro_ni_se_toca() {
        let casa = Casa::nueva("de-kiri");
        let ruta = |nombre: &str| casa.sitio().join(nombre);
        let del_otro = b"\xff\xfe del otro\r\nsin tocar\n";
        for (nombre, dice) in [("a@v1", &b"uno\r\n"[..]), ("a.md", b"dos\r\n"), ("nuevo.md", b"x"), ("igual.md", b"uno\r\n"), ("otro.md", del_otro), ("a mano.md", b"tres")] {
            std::fs::write(ruta(nombre), dice).unwrap();
        }
        let tocados = [
            tocado(&ruta("a.md"), Some("a@v1"), Some("dos\n")),
            tocado(&ruta("nuevo.md"), None, Some("x")),
            tocado(&ruta("igual.md"), Some("a@v1"), Some("uno\n")),
            tocado(&ruta("a mano.md"), Some("a@v1"), Some("dos\n")),
            tocado(&ruta("sin copia.md"), Some("no está"), None),
            // Lo borró ella, y así sigue: nadie más lo ha tocado.
            Tocado { borro: true, ..tocado(&ruta("borrado.md"), Some("a@v1"), None) },
        ];
        let (vuelven, no) = los_de_kiri(&tocados, &[], casa.sitio(), casa.sitio());
        let vistos: Vec<_> = vuelven.iter().map(|uno| (uno.ruta.clone(), uno.otra_mano)).collect();
        assert_eq!(vistos, [
            (ruta("a.md"), false), (ruta("nuevo.md"), false), (ruta("a mano.md"), true), (ruta("borrado.md"), false),
        ]);
        assert_eq!(no, [ruta("sin copia.md")]);
        let vuelto = vuelve(&Quien::Kiri, &vuelven, &[ruta("a mano.md")], ruta("copia")).unwrap();
        assert_eq!((vuelto.archivos.len(), vuelto.no.len()), (3, 0));
        let hay = |nombre: &str| copia::lee(&ruta(nombre)).unwrap();
        assert_eq!([hay("a.md"), hay("borrado.md"), hay("nuevo.md")], [Some(b"uno\r\n".to_vec()), Some(b"uno\r\n".to_vec()), None]);
        assert_eq!([hay("otro.md"), hay("a mano.md")], [Some(del_otro.to_vec()), Some(b"tres".to_vec())]);
        // Si algo cambia entre que se enseña y se dice que sí, no se toca nada.
        std::fs::write(ruta("a.md"), "dos\r\n").unwrap();
        let (vuelven, _) = los_de_kiri(&tocados[..1], &[], casa.sitio(), casa.sitio());
        std::fs::write(ruta("a.md"), "recién escrito").unwrap();
        assert!(vuelve(&Quien::Kiri, &vuelven, &[], ruta("copia 2")).unwrap_err().contains("Nothing was touched"));
        assert_eq!(hay("a.md"), Some(b"reci\xc3\xa9n escrito".to_vec()));
    }

    #[test]
    fn se_mira_en_el_disco_si_de_verdad_ha_vuelto() {
        let casa = Casa::nueva("vuelto");
        std::fs::write(casa.sitio().join("c@v1"), "uno\r\n").unwrap();
        let carta = casa.sitio().join("carta.md");
        std::fs::write(&carta, "dos").unwrap();
        let visto = mira(carta.clone(), &[tocado(&carta, Some("c@v1"), None)], casa.sitio()).unwrap();
        assert!(!ha_vuelto(&visto));
        visto.vuelve().unwrap();
        assert!(ha_vuelto(&visto));
        let visto = mira(carta.clone(), &[tocado(&carta, None, None)], casa.sitio()).unwrap();
        assert!(!ha_vuelto(&visto));
        visto.vuelve().unwrap();
        assert!(ha_vuelto(&visto));
    }
}

/// Ways out to somewhere else. Nothing behind one is read into a deletion, deleted or written over.
#[cfg(test)]
mod links {
    use std::fs;
    use std::process::Command;

    use super::super::copia::behind_a_link;
    use super::*;
    use crate::repo::pruebas::Carpeta;

    /// A project and a folder that is not its own. The links are taken away first, so that removing the throwaway folders
    /// cannot go through them.
    struct Stage {
        links: Vec<PathBuf>,
        project: PathBuf,
        outside: PathBuf,
        base: Carpeta,
    }

    impl Stage {
        fn new(name: &str) -> Self {
            let base = Carpeta::nueva(&format!("volver-links-{name}"));
            let (project, outside) = (base.join("project"), base.join("outside"));
            fs::create_dir_all(&project).unwrap();
            fs::create_dir_all(&outside).unwrap();
            Self { links: vec![], project, outside, base }
        }

        fn junction(&mut self, link: &str, to: &Path) {
            let link = self.path(link);
            let made = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(to).output().unwrap();
            assert!(made.status.success(), "{made:?}");
            self.links.push(link);
        }

        /// From the project, with the separators of Windows.
        fn path(&self, name: &str) -> PathBuf {
            name.split('/').fold(self.project.clone(), |path, part| path.join(part))
        }

        fn write(&self, name: &str, says: &str) -> PathBuf {
            let path = self.path(name);
            copia::deja(&path, Some(says.as_bytes())).unwrap();
            path
        }

        fn theirs(&self, name: &str) -> Option<String> {
            fs::read_to_string(self.outside.join(name)).ok()
        }

        /// The folder is moved aside and a way out takes its place.
        fn swap(&mut self, folder: &str) {
            let path = self.path(folder);
            fs::rename(&path, self.base.join("aside")).unwrap();
            let outside = self.outside.clone();
            self.junction(folder, &outside);
        }

        /// What the AI touched: a copy of how it was, and how it left it.
        fn touched(&self, name: &str, was: Option<&str>, left: &str) -> Tocado {
            let copy = was.map(|was| {
                let copy = format!("{}@v1", name.replace('/', "-"));
                fs::write(self.base.join(&copy), was).unwrap();
                copy
            });
            let left = Some(left.to_string());
            Tocado { ruta: self.path(name), copia: copy, dejo: left, exacto: None, borro: false, cuando: None, otra_mano: false, con: vec![], parecidos: vec![] }
        }

        fn look(&self, touched: &[Tocado]) -> (Vec<Archivo>, Vec<PathBuf>) {
            los_de_kiri(touched, &[], &self.base, &self.project)
        }

        fn go_back(&self, files: &[Archivo]) -> Result<Vuelto, String> {
            vuelve(&Quien::Kiri, files, &[], self.base.join("copies"))
        }
    }

    impl Drop for Stage {
        fn drop(&mut self) {
            for link in self.links.drain(..).rev() {
                fs::remove_dir(link).ok();
            }
        }
    }

    #[test]
    fn a_link_in_the_project_or_on_the_way_outside_it_is_seen() {
        let mut stage = Stage::new("seen");
        let outside = stage.outside.clone();
        stage.junction("way", &outside);
        stage.write("real/a.md", "a");
        let behind = |name: &str| behind_a_link(&stage.path(name), &stage.project);
        assert!(behind("way") && behind("way/a.md") && behind("WAY/deep/not yet.md"));
        assert!(!behind("real/a.md") && !behind("not yet/at all.md"));
        // How the project itself is reached is the person's own: a link to it changes nothing inside.
        let through = stage.base.join("through");
        let made = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&through).arg(&stage.project).output().unwrap();
        assert!(made.status.success(), "{made:?}");
        assert!(!behind_a_link(&through.join("real").join("a.md"), &through));
        // Reached from outside the project, it is a way out as any other.
        assert!(behind_a_link(&through.join("real").join("a.md"), &stage.project));
        fs::remove_dir(&through).unwrap();
    }

    #[test]
    fn a_folder_replaced_by_a_link_since_is_neither_read_nor_written() {
        let mut stage = Stage::new("since");
        stage.write("web/page.md", "after\n");
        stage.write("web/new.md", "new\n");
        stage.write("menu.md", "after\n");
        let touched = [
            stage.touched("web/page.md", Some("before\n"), "after\n"),
            stage.touched("web/new.md", None, "new\n"),
            stage.touched("menu.md", Some("before\n"), "after\n"),
        ];
        // Since then `web` leads somewhere else, where the same names say the same.
        fs::write(stage.outside.join("page.md"), "after\n").unwrap();
        fs::write(stage.outside.join("new.md"), "new\n").unwrap();
        stage.swap("web");
        let (files, not) = stage.look(&touched);
        assert_eq!(files.iter().map(|file| file.ruta.clone()).collect::<Vec<_>>(), [stage.path("menu.md")]);
        assert_eq!(not, [stage.path("web/page.md"), stage.path("web/new.md")]);
        stage.go_back(&files).unwrap();
        assert_eq!([stage.theirs("page.md"), stage.theirs("new.md")], [Some("after\n".into()), Some("new\n".into())]);
    }

    #[test]
    fn links_inside_leading_up_or_where_a_file_was_are_left() {
        let mut stage = Stage::new("kinds");
        fs::write(stage.outside.join("theirs.md"), "theirs\n").unwrap();
        let (outside, project) = (stage.outside.clone(), stage.project.clone());
        stage.junction("shortcut", &outside);
        // One that leads back up, and one where a file was.
        stage.junction("up", &project);
        stage.junction("was-a-file", &outside);
        let touched = [
            stage.touched("shortcut/theirs.md", None, "theirs\n"),
            stage.touched("up/shortcut/theirs.md", Some("mine\n"), "theirs\n"),
            stage.touched("was-a-file", Some("a file\n"), "a file\n"),
        ];
        let (files, not) = stage.look(&touched);
        assert_eq!((files.len(), not.len()), (0, 3));
        assert_eq!(stage.theirs("theirs.md").as_deref(), Some("theirs\n"));
    }

    #[test]
    fn a_file_moved_into_a_link_takes_its_other_end_with_it() {
        let mut stage = Stage::new("moved");
        stage.write("from/a.md", "moved\n");
        fs::remove_file(stage.path("from/a.md")).unwrap();
        fs::write(stage.outside.join("a.md"), "moved\n").unwrap();
        let outside = stage.outside.clone();
        stage.junction("to", &outside);
        let mut there = stage.touched("to/a.md", None, "moved\n");
        let mut gone = stage.touched("from/a.md", Some("moved\n"), "");
        (gone.borro, gone.dejo) = (true, None);
        (there.con, gone.con) = (vec![gone.ruta.clone()], vec![there.ruta.clone()]);
        let (files, not) = stage.look(&[gone, there]);
        assert_eq!((files.len(), not.len()), (0, 2), "taking it from there would lose it");
        assert_eq!(stage.theirs("a.md").as_deref(), Some("moved\n"));
    }

    #[test]
    fn a_folder_that_becomes_a_link_after_looking_stops_it_and_nothing_is_touched() {
        let mut stage = Stage::new("after-looking");
        stage.write("web/page.md", "after\n");
        stage.write("web/new.md", "new\n");
        let touched = [stage.touched("web/page.md", Some("before\n"), "after\n"), stage.touched("web/new.md", None, "new\n")];
        let (files, not) = stage.look(&touched);
        assert_eq!((files.len(), not.len()), (2, 0));
        fs::write(stage.outside.join("page.md"), "after\n").unwrap();
        fs::write(stage.outside.join("new.md"), "new\n").unwrap();
        stage.swap("web");
        assert!(stage.go_back(&files).unwrap_err().contains("Nothing was touched"));
        assert_eq!([stage.theirs("page.md"), stage.theirs("new.md")], [Some("after\n".into()), Some("new\n".into())]);
    }

    #[test]
    fn undoing_does_not_go_through_a_folder_that_has_become_a_link() {
        let mut stage = Stage::new("undo");
        stage.write("web/page.md", "after\n");
        stage.write("web/new.md", "new\n");
        stage.write("web/kept.md", "by hand\n");
        let touched = [stage.touched("web/page.md", Some("before\n"), "after\n"), stage.touched("web/new.md", None, "new\n")];
        let (files, _) = stage.look(&touched);
        let done = stage.go_back(&files).unwrap();
        assert_eq!(done.archivos.len(), 2);
        // Outside it is just as going back left it, which is what undoing looks at.
        fs::write(stage.outside.join("page.md"), "before\n").unwrap();
        stage.swap("web");
        let copy = Copia::abre(&done.copia).unwrap();
        assert_eq!(copy.sigue_igual(&stage.path("web/page.md")), Some(false));
        let undone = copy.deshace();
        assert_eq!((undone.archivos, undone.tocados.len()), (0, 2));
        copy.repone(&stage.path("web/page.md")).unwrap_err();
        assert_eq!([stage.theirs("page.md"), stage.theirs("new.md")], [Some("before\n".into()), None]);
    }
}
