//! La copia de cómo estaban los archivos justo antes de volver atrás. Es lo que deja deshacerlo, y de donde salen los
//! que la persona ha pedido que se queden como están.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

use rust_i18n::t;
use serde::{Deserialize, Serialize};

use crate::guardado::{escribe_json, insiste};
use crate::handoff::back::remove_bare;
use crate::handoff::folded;
use super::punto::mismo;
use crate::piezas::ahora;

/// Lo que se guardan. Una que se deshace, o que ya nadie va a deshacer, no hace falta más.
const UN_MES: Duration = Duration::from_secs(30 * 86_400);
const INDICE: &str = "indice.json";
/// Lo hablado, si la IA no lo guarda ella: va en la misma carpeta.
pub const HABLADO: &str = "hablado.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Copia {
    #[serde(skip)]
    carpeta: PathBuf,
    archivos: Vec<Copiado>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Copiado {
    ruta: PathBuf,
    /// Cómo se llama aquí dentro. Sin nombre, es que no estaba.
    antes: Option<String>,
    /// Cómo quedó al volver: si luego ha cambiado, al deshacer no se pisa.
    despues: Option<String>,
    /// Where it really was when this copy was made: if a link has been put on the way since, it is not written.
    #[serde(default)]
    place: Option<PathBuf>,
}

impl Copiado {
    fn leads_where_it_did(&self) -> bool {
        self.place.as_ref().is_none_or(|place| mismo(place, &real_place(&self.ruta)))
    }

    /// The file it is a note of, however its name is written.
    fn of_file(&self) -> String {
        let place = self.place.clone().unwrap_or_else(|| real_place(&self.ruta));
        folded(&place.to_string_lossy())
    }

    /// Leaves the file saying that, under the name it had then: a rename that only changed capitals is taken back too.
    /// If it cannot be written it keeps the name it has.
    fn put_under_its_name(&self, como: Option<&[u8]>) -> io::Result<()> {
        let same = |one: &str, other: &str| folded(one) == folded(other);
        let had = self.place.as_deref().and_then(Path::file_name).filter(|had| {
            self.ruta.file_name().is_some_and(|name| same(&name.to_string_lossy(), &had.to_string_lossy()))
        });
        let (Some(had), Some(como)) = (had, como) else { return deja(&self.ruta, como) };
        let named = self.ruta.with_file_name(had);
        let has = real_place(&self.ruta).file_name().filter(|has| *has != had && self.ruta.exists()).map(|has| {
            self.ruta.with_file_name(has)
        });
        if let Some(has) = &has {
            insiste(10, || fs::rename(has, &named))?;
        }
        deja(&named, Some(como)).inspect_err(|_| {
            if let Some(has) = &has {
                fs::rename(&named, has).ok();
            }
        })
    }
}

/// Un archivo, cómo estaba y cómo ha quedado. Sin nada, es que no está.
pub type Cambiado = (PathBuf, Option<Vec<u8>>, Option<Vec<u8>>);

/// Cómo ha ido al deshacer.
#[derive(Debug, Default, PartialEq)]
pub struct Deshecho {
    pub archivos: usize,
    /// Los que han cambiado después de volver: se quedan como están.
    pub tocados: Vec<PathBuf>,
    /// Los que Windows no ha dejado escribir.
    pub no: Vec<PathBuf>,
}

impl Copia {
    /// Guarda cómo está ahora cada uno. O todos o ninguno: si uno falla, no se puede seguir.
    pub fn haz(carpeta: PathBuf, rutas: &[PathBuf]) -> anyhow::Result<Self> {
        fs::create_dir_all(&carpeta)?;
        let archivos: io::Result<Vec<Copiado>> = rutas
            .iter()
            .enumerate()
            .map(|(ix, ruta)| {
                let nombre = format!("{ix}-antes");
                let habia = lee(ruta)?;
                if let Some(habia) = &habia {
                    fs::write(carpeta.join(&nombre), habia)?;
                }
                let place = Some(real_place(ruta));
                Ok(Copiado { ruta: ruta.clone(), antes: habia.map(|_| nombre), despues: None, place })
            })
            .collect();
        let copia = Self { carpeta, archivos: archivos? };
        copia.apunta()?;
        Ok(copia)
    }

    pub fn abre(carpeta: &Path) -> Option<Self> {
        let copia: Self = serde_json::from_slice(&fs::read(carpeta.join(INDICE)).ok()?).ok()?;
        Some(Self { carpeta: carpeta.into(), ..copia })
    }

    pub fn carpeta(&self) -> &Path {
        &self.carpeta
    }

    fn apunta(&self) -> anyhow::Result<()> {
        escribe_json(&self.carpeta.join(INDICE), self)
    }

    fn dentro(&self, nombre: &Option<String>) -> io::Result<Option<Vec<u8>>> {
        nombre.as_ref().map(|nombre| fs::read(self.carpeta.join(nombre))).transpose()
    }

    /// Adds files that are about to go back some other way, as they are now. All or none.
    pub fn also(&mut self, rutas: &[PathBuf]) -> anyhow::Result<()> {
        let mut more = vec![];
        for (ix, ruta) in rutas.iter().enumerate() {
            let nombre = format!("{}-{ix}-also", self.archivos.len());
            let habia = file(ruta)?;
            if let Some(habia) = &habia {
                fs::write(self.carpeta.join(&nombre), habia)?;
            }
            let place = Some(real_place(ruta));
            more.push(Copiado { ruta: ruta.clone(), antes: habia.map(|_| nombre), despues: None, place });
        }
        self.archivos.extend(more);
        // Undone in this order, the ones noted before among them: all that were not there go first, so that a folder can
        // take a file's place again, and a file a folder's.
        self.archivos.sort_by_key(|one| one.antes.is_some());
        self.apunta()
    }

    /// Si ese archivo sigue como quedó al volver. Nada, si no es de los que volvieron.
    pub fn sigue_igual(&self, ruta: &Path) -> Option<bool> {
        let notes = self.by_file().into_iter().find(|notes| notes.iter().any(|uno| uno.ruta == ruta))?;
        Some(self.unchanged(&notes))
    }

    /// The notes, those of one file together, in the order they have. Windows takes two names that differ only in
    /// capitals for one file, and a rename of that kind leaves a note under each.
    fn by_file(&self) -> Vec<Vec<&Copiado>> {
        let mut at = HashMap::new();
        let mut files: Vec<Vec<&Copiado>> = vec![];
        for uno in &self.archivos {
            let ix = *at.entry(uno.of_file()).or_insert(files.len());
            if ix == files.len() {
                files.push(vec![]);
            }
            files[ix].push(uno);
        }
        files
    }

    /// Whether the file those notes are of is still as going back left it. Of two names, the one it was written under
    /// says what is there.
    fn unchanged(&self, notes: &[&Copiado]) -> bool {
        let left = notes.iter().find_map(|uno| uno.despues.clone());
        notes.iter().all(|uno| uno.leads_where_it_did())
            && matches!((file(&notes[0].ruta), self.dentro(&left)), (Ok(hay), Ok(quedo)) if hay == quedo)
    }

    /// Deja ese archivo como estaba.
    pub fn repone(&self, ruta: &Path) -> io::Result<()> {
        let Some(suyo) = self.archivos.iter().find(|uno| uno.ruta == ruta) else { return Ok(()) };
        if !suyo.leads_where_it_did() {
            return Err(io::Error::other(t!("undo.leads_elsewhere").into_owned()));
        }
        deja(ruta, self.dentro(&suyo.antes)?.as_deref())
    }

    /// Ya han vuelto esos: se apunta cómo han quedado. De los demás no hay nada que deshacer.
    pub fn han_vuelto(&mut self, rutas: &[PathBuf]) -> anyhow::Result<()> {
        self.archivos.retain(|uno| rutas.contains(&uno.ruta));
        for (ix, uno) in self.archivos.iter_mut().enumerate() {
            let nombre = format!("{ix}-despues");
            uno.despues = match file(&uno.ruta)? {
                Some(queda) => {
                    fs::write(self.carpeta.join(&nombre), queda)?;
                    Some(nombre)
                }
                None => None,
            };
        }
        self.apunta()
    }

    /// As `han_vuelto`, for those added with `also`: each is noted as what was written there, not as the disk has it by
    /// now, so that what has been saved there since is the person's and stays. Those noted `before` are left as they
    /// were noted, and of those added only the ones written stay.
    pub fn wrote(&mut self, before: &[PathBuf], written: &[(PathBuf, Option<Vec<u8>>)]) -> anyhow::Result<()> {
        let of = |ruta: &PathBuf| written.iter().find(|(path, _)| path == ruta);
        self.archivos.retain(|uno| before.contains(&uno.ruta) || of(&uno.ruta).is_some());
        for (ix, uno) in self.archivos.iter_mut().enumerate() {
            let Some((_, says)) = of(&uno.ruta) else { continue };
            uno.despues = match says {
                Some(says) => {
                    let nombre = format!("{ix}-wrote");
                    fs::write(self.carpeta.join(&nombre), says)?;
                    Some(nombre)
                }
                None => None,
            };
        }
        self.apunta()
    }

    /// Lo que cambió al volver: cómo estaba cada uno y cómo quedó.
    pub fn lo_vuelto(&self) -> Vec<Cambiado> {
        let suyos = self.archivos.iter().filter_map(|uno| {
            Some((uno.ruta.clone(), self.dentro(&uno.antes).ok()?, self.dentro(&uno.despues).ok()?))
        });
        suyos.collect()
    }

    /// Los devuelve a como estaban antes de volver, menos los que hayan cambiado desde entonces.
    pub fn deshace(&self) -> Deshecho {
        let mut fin = Deshecho::default();
        for notes in self.by_file() {
            let uno = notes[0];
            if !self.unchanged(&notes) {
                fin.tocados.push(uno.ruta.clone());
                continue;
            }
            let antes = notes.iter().find_map(|uno| uno.antes.clone());
            // Folders left where the file was. Only a tree with no file and no way out anywhere in it is taken away, and
            // nothing is looked for behind a link that is there instead.
            if antes.is_some() && fs::symlink_metadata(&uno.ruta).is_ok_and(|about| about.is_dir()) {
                remove_bare(&uno.ruta).ok();
            }
            if self.dentro(&antes).and_then(|habia| uno.put_under_its_name(habia.as_deref())).is_ok() {
                fin.archivos += 1;
            } else {
                fin.no.push(uno.ruta.clone());
            }
        }
        fin
    }
}

/// Whether that path leads out through a junction or a symbolic link: one inside the project, or anywhere on the way to a
/// file outside it. How the project itself is reached is the person's own business.
pub fn behind_a_link(path: &Path, project: &Path) -> bool {
    let low = |part: Component| part.as_os_str().to_string_lossy().to_lowercase();
    let own: Vec<String> = project.components().map(low).collect();
    let inside = path.components().take(own.len()).map(low).eq(own.iter().cloned());
    let skip = if inside { own.len() } else { 0 };
    let mut here = PathBuf::new();
    path.components().enumerate().any(|(n, part)| {
        here.push(part);
        n >= skip && matches!(part, Component::Normal(_)) && fs::symlink_metadata(&here).is_ok_and(|about| about.is_symlink())
    })
}

/// Where that path really is on the disk, through whatever links are on the way. What is not there yet hangs from the
/// nearest folder that is. Two looks give something else if a link has been put in or taken out in between.
pub fn real_place(path: &Path) -> PathBuf {
    let found = path.ancestors().find_map(|above| {
        let real = fs::canonicalize(above).ok()?;
        let rest = path.strip_prefix(above).ok()?;
        Some(if rest.as_os_str().is_empty() { real } else { real.join(rest) })
    });
    found.unwrap_or_else(|| path.to_path_buf())
}

/// Nada, si no está.
pub fn lee(ruta: &Path) -> io::Result<Option<Vec<u8>>> {
    match insiste(5, || fs::read(ruta)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// As `lee`, for a place that may be a folder now, or be inside what is a file now: there is no file there.
fn file(ruta: &Path) -> io::Result<Option<Vec<u8>>> {
    if ruta.is_dir() {
        return Ok(None);
    }
    match lee(ruta) {
        Err(error) if error.kind() == io::ErrorKind::NotADirectory => Ok(None),
        read => read,
    }
}

/// Lo deja así. Sin nada, lo quita.
pub fn deja(ruta: &Path, como: Option<&[u8]>) -> io::Result<()> {
    match como {
        Some(como) => {
            if let Some(carpeta) = ruta.parent() {
                fs::create_dir_all(carpeta)?;
            }
            insiste(10, || fs::write(ruta, como))
        }
        None if ruta.exists() => insiste(10, || fs::remove_file(ruta)),
        None => Ok(()),
    }
}

/// Dónde guardar la próxima, dentro de lo de kiri. Quita las suyas que tengan más de un mes.
pub fn sitio_para(sitio: &Path, hilo: u64) -> PathBuf {
    let todas = sitio.join("vueltas");
    for una in fs::read_dir(&todas).into_iter().flatten().flatten() {
        let vieja = una.metadata().and_then(|datos| datos.modified()).is_ok_and(|cuando| {
            SystemTime::now().duration_since(cuando).is_ok_and(|hace| hace > UN_MES)
        });
        // Solo lo que tiene pinta de ser suyo.
        if vieja && [INDICE, HABLADO].iter().any(|suyo| una.path().join(suyo).is_file()) {
            fs::remove_dir_all(una.path()).ok();
        }
    }
    let cuando = ahora();
    (0..).map(|otra| todas.join(format!("{hilo}-{}", cuando + otra))).find(|una| !una.exists()).unwrap_or(todas)
}

#[cfg(test)]
mod pruebas {
    use super::super::antes::pruebas::Casa;
    use super::*;

    #[test]
    fn al_deshacer_todo_queda_como_estaba() {
        let casa = Casa::nueva("copia");
        let [carta, nuevo, borrado, fuera] = ["carta.md", "sub/nuevo.rs", "borrado.txt", "fuera.txt"].map(|uno| casa.sitio().join(uno));
        let pon = |ruta: &Path, dice: &str| deja(ruta, Some(dice.as_bytes())).unwrap();
        let dice = |ruta: &Path| lee(ruta).unwrap().map(|bytes| String::from_utf8(bytes).unwrap());
        for (ruta, que) in [(&carta, "uno\r\ndos"), (&nuevo, "nuevo"), (&fuera, "a mano")] {
            pon(ruta, que);
        }
        let todos = [&carta, &nuevo, &borrado, &fuera].map(Clone::clone);
        let mut copia = Copia::haz(sitio_para(casa.sitio(), 7), &todos).unwrap();
        // Vuelve: uno cambia, otro se quita, otro aparece, y el de la persona se repone.
        pon(&carta, "uno");
        deja(&nuevo, None).unwrap();
        pon(&borrado, "estaba");
        pon(&fuera, "pisado");
        copia.repone(&fuera).unwrap();
        assert_eq!(dice(&fuera).as_deref(), Some("a mano"));
        copia.han_vuelto(&todos[..3]).unwrap();
        // Lo que ha cambiado después de volver no se pisa.
        pon(&fuera, "otra cosa");
        let abierta = Copia::abre(copia.carpeta()).unwrap();
        assert_eq!(abierta, copia);
        let quedo = |ruta: &PathBuf| copia.lo_vuelto().into_iter().find(|uno| uno.0 == *ruta).map(|uno| (uno.1, uno.2));
        assert_eq!(quedo(&nuevo), Some((Some(b"nuevo".to_vec()), None)));
        assert_eq!(quedo(&borrado), Some((None, Some(b"estaba".to_vec()))));
        assert_eq!([&carta, &borrado, &fuera].map(|uno| abierta.sigue_igual(uno)), [Some(true), Some(true), None]);
        assert_eq!(abierta.deshace(), Deshecho { archivos: 3, ..Deshecho::default() });
        assert_eq!([&carta, &nuevo, &borrado, &fuera].map(|uno| dice(uno)), [
            Some("uno\r\ndos".to_string()), Some("nuevo".into()), None, Some("otra cosa".into()),
        ]);
    }

    #[test]
    fn lo_que_ha_cambiado_despues_de_volver_no_se_pisa() {
        let casa = Casa::nueva("copia-tocada");
        let carta = casa.sitio().join("carta.md");
        fs::write(&carta, "antes").unwrap();
        let mut copia = Copia::haz(sitio_para(casa.sitio(), 7), std::slice::from_ref(&carta)).unwrap();
        fs::write(&carta, "vuelto").unwrap();
        copia.han_vuelto(std::slice::from_ref(&carta)).unwrap();
        fs::write(&carta, "la persona ha seguido").unwrap();
        assert_eq!(copia.deshace(), Deshecho { tocados: vec![carta.clone()], ..Deshecho::default() });
        assert_eq!(fs::read_to_string(&carta).unwrap(), "la persona ha seguido");
        // La siguiente no va encima de esta.
        assert_ne!(sitio_para(casa.sitio(), 7), copia.carpeta());
    }

    #[test]
    fn what_is_added_to_a_copy_is_undone_too_also_where_a_file_and_a_folder_swapped() {
        let casa = Casa::nueva("copia-also");
        let [ais, gone, renamed, was, inside, swapped] =
            ["ai.md", "gone.md", "new name.md", "old name.md", "one/now.md", "one"].map(|one| casa.sitio().join(one));
        let pon = |ruta: &Path, dice: &str| deja(ruta, Some(dice.as_bytes())).unwrap();
        let dice = |ruta: &Path| fs::read_to_string(ruta).ok();
        pon(&ais, "after");
        pon(&renamed, "the recipe");
        pon(&inside, "a folder now");
        let mut copia = Copia::haz(sitio_para(casa.sitio(), 7), std::slice::from_ref(&ais)).unwrap();
        pon(&ais, "before");
        copia.han_vuelto(std::slice::from_ref(&ais)).unwrap();
        let more = [&inside, &swapped, &gone, &was, &renamed].map(Clone::clone);
        copia.also(&more).unwrap();
        // They go back some other way.
        fs::remove_file(&inside).unwrap();
        fs::remove_dir(casa.sitio().join("one")).unwrap();
        pon(&swapped, "a file");
        pon(&gone, "back again");
        fs::rename(&renamed, &was).unwrap();
        let all: Vec<PathBuf> = [ais.clone()].into_iter().chain(more).collect();
        copia.han_vuelto(&all).unwrap();
        let undone = Copia::abre(copia.carpeta()).unwrap().deshace();
        assert_eq!(undone, Deshecho { archivos: 6, ..Deshecho::default() });
        assert_eq!([&ais, &gone, &renamed, &was, &inside].map(|one| dice(one)), [
            Some("after".to_string()), None, Some("the recipe".into()), None, Some("a folder now".into()),
        ]);
    }

    #[test]
    fn what_went_back_another_way_is_noted_as_written_not_as_the_disk_has_it() {
        let casa = Casa::nueva("copia-wrote");
        let [ais, written, recycled, left] = ["ai.md", "written.md", "made.md", "left.md"].map(|one| casa.sitio().join(one));
        let pon = |ruta: &Path, dice: &str| deja(ruta, Some(dice.as_bytes())).unwrap();
        let dice = |ruta: &Path| fs::read_to_string(ruta).ok();
        for one in [&ais, &written, &recycled, &left] {
            pon(one, "after");
        }
        let mut copia = Copia::haz(sitio_para(casa.sitio(), 7), std::slice::from_ref(&ais)).unwrap();
        pon(&ais, "before");
        copia.han_vuelto(std::slice::from_ref(&ais)).unwrap();
        copia.also(&[written.clone(), recycled.clone(), left.clone()]).unwrap();
        // The person saves all of them after they were written and before that is noted.
        for one in [&ais, &written, &recycled, &left] {
            pon(one, "mine");
        }
        let wrote = [(written.clone(), Some(b"before".to_vec())), (recycled.clone(), None)];
        copia.wrote(std::slice::from_ref(&ais), &wrote).unwrap();
        let abierta = Copia::abre(copia.carpeta()).unwrap();
        assert_eq!(abierta.sigue_igual(&left), None);
        let undone = abierta.deshace();
        assert_eq!((undone.archivos, undone.tocados.len(), undone.no.len()), (0, 3, 0));
        assert_eq!([&ais, &written, &recycled].map(|one| dice(one)), [(); 3].map(|()| Some("mine".to_string())));
    }

    /// The checkpoint had `docs/sub/x.md` and there was a file called `docs`: that has gone back, and is noted.
    fn a_file_swapped_for_two_folders(name: &str) -> (Casa, Copia, PathBuf, PathBuf) {
        let casa = Casa::nueva(name);
        let (docs, inside) = (casa.sitio().join("docs"), casa.sitio().join("docs").join("sub").join("x.md"));
        fs::write(&docs, "a file").unwrap();
        let mut copia = Copia::haz(sitio_para(casa.sitio(), 7), &[]).unwrap();
        copia.also(&[inside.clone(), docs.clone()]).unwrap();
        fs::remove_file(&docs).unwrap();
        deja(&inside, Some(b"inside")).unwrap();
        copia.wrote(&[], &[(docs.clone(), None), (inside.clone(), Some(b"inside".to_vec()))]).unwrap();
        (casa, copia, docs, inside)
    }

    #[test]
    fn a_file_that_had_taken_the_place_of_two_folders_comes_back_on_undo() {
        let (_casa, copia, docs, _) = a_file_swapped_for_two_folders("copia-nested");
        assert_eq!(copia.deshace(), Deshecho { archivos: 2, ..Deshecho::default() });
        assert_eq!(fs::read_to_string(&docs).unwrap(), "a file");
    }

    #[test]
    fn undo_takes_away_no_folder_that_holds_a_file_or_a_way_out() {
        let (_casa, copia, docs, inside) = a_file_swapped_for_two_folders("copia-nested-file");
        let mine = inside.with_file_name("mine.md");
        fs::write(&mine, "mine").unwrap();
        assert_eq!(copia.deshace(), Deshecho { archivos: 1, no: vec![docs.clone()], ..Deshecho::default() });
        assert_eq!(fs::read_to_string(&mine).unwrap(), "mine");

        let (casa, copia, docs, inside) = a_file_swapped_for_two_folders("copia-nested-way");
        let (outside, way) = (casa.sitio().join("outside"), inside.with_file_name("way"));
        fs::create_dir_all(outside.join("empty")).unwrap();
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&way).arg(&outside).output().unwrap();
        assert!(made.status.success(), "{made:?}");
        let undone = copia.deshace();
        let stands = (fs::symlink_metadata(&way).is_ok_and(|about| about.is_symlink()), outside.join("empty").is_dir());
        // Taken away before anything can fail: removing the throwaway folder must not go through it.
        fs::remove_dir(&way).ok();
        assert_eq!(undone, Deshecho { archivos: 1, no: vec![docs], ..Deshecho::default() });
        assert_eq!(stands, (true, true));
    }

    #[test]
    fn si_uno_no_se_puede_copiar_no_hay_copia() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let casa = Casa::nueva("copia-cogida");
        let carta = casa.sitio().join("carta.md");
        fs::write(&carta, "antes").unwrap();
        let _cogida = fs::File::options().read(true).share_mode(0).open(&carta).unwrap();
        assert!(Copia::haz(sitio_para(casa.sitio(), 7), &[carta]).is_err());
    }
}
