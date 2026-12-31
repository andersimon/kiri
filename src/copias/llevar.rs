//! Llevar los cambios de una copia a la carpeta de verdad, y volver a dejarla sin ellos.
//!
//! Es todo o nada. Primero se junta en git, sin tocar un archivo: si algo choca, ahí se acaba. Luego se preparan los
//! archivos nuevos aparte, se comprueba que nadie ha cambiado nada mientras tanto y se cambian uno a uno, apartando
//! antes el que hubiera. Si algo falla a mitad, o kiri se cierra, se vuelve atrás con lo apartado.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

use anyhow::Context as _;
use rust_i18n::t;
use serde::{Deserialize, Serialize};

use super::equipaje::menos_lo_que_vino;
use super::{
    Copia, Git, Hoja, IGNORADOS, Instantanea, MARCA, MARCAS, Sitios, comprueba, dentro, en_trozos, guarda, hojas, instantanea,
    lo_que_falta, sitios,
};
use crate::guardado::{Lectura, escribe_json, insiste, lee_json};
use crate::repo;
use crate::volver::copia::behind_a_link;

/// Lo que hay que recordar de una copia con la que la persona se ha quedado, para poder deshacerlo. Lo guarda git,
/// aparte de las ramas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Llevada {
    /// La carpeta de verdad sin los cambios de esta copia y con ellos.
    pub antes: String,
    pub despues: String,
    /// Cómo estaba de verdad justo al llevarlos: con los de otra copia, si ya estaban.
    pub habia: String,
    /// Cómo estaba la copia.
    pub copia: String,
    pub archivos: usize,
    /// Lo que se queda en la copia porque git no lo sigue.
    #[serde(default)]
    pub sin: Vec<String>,
    /// Lo que se queda porque no se deja leer.
    #[serde(default)]
    pub sin_leer: Vec<String>,
}

/// Lo que ha cambiado en la carpeta de verdad. Va escrito con el plan: si kiri se cierra antes de apuntarlo en la lista
/// de las copias, se apunta al volver a abrirlo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hecho {
    /// «claude-3».
    pub copia: String,
    /// Lo que se ha llevado de ella. `None`: se ha sacado.
    pub llevada: Option<Llevada>,
    /// La otra copia, si a la vez se han sacado los cambios de una.
    pub en_vez_de: Option<String>,
    /// Lo que se cambió en la carpeta después de llevar lo que ahora se ha sacado. Ahí sigue.
    pub se_queda: Vec<String>,
    /// Cómo estaba la carpeta.
    habia: String,
}

#[derive(Debug)]
pub enum NoSePuede {
    /// En estos archivos la carpeta de verdad ha cambiado lo mismo. No se ha tocado nada.
    Chocan(Vec<String>),
    /// Lo que haya pasado, en una frase. Tampoco se ha tocado nada.
    Porque(String),
    /// Ha fallado, y al volver atrás también: qué falta y dónde está. Se vuelve a intentar al abrir kiri.
    AMedias(String),
}

impl From<anyhow::Error> for NoSePuede {
    fn from(error: anyhow::Error) -> Self {
        Self::Porque(format!("{error:#}"))
    }
}

/// De una en una: dos a la vez en la misma carpeta se desharían la una a la otra.
pub(super) fn turno() -> MutexGuard<'static, ()> {
    static TURNO: Mutex<()> = Mutex::new(());
    TURNO.lock().unwrap_or_else(|roto| roto.into_inner())
}

/// Lleva los cambios de la copia a la carpeta de verdad y los deja ahí sin guardar en git. Si ya están los de `otra`,
/// se cambian por estos en la misma jugada.
pub fn lleva(copia: &Copia, otra: Option<&Copia>) -> Result<Hecho, NoSePuede> {
    let _turno = turno();
    let mudanza = Mudanza::de(copia, otra)?;
    mudanza.recupera()?;
    comprueba(copia)?;
    let conocido = std::slice::from_ref(&copia.base);
    let suya = instantanea(&copia.raiz, conocido, "The copy as it was")?;
    let suyas = hojas(mudanza.git(), &suya.arbol)?;
    let con_su_git = suyas.iter().find(|(_, hoja)| hoja.es_otro_git()).map(|(ruta, _)| ruta);
    if let Some(ruta) = suya.aparte.first().or(con_su_git) {
        let ruta = ruta.trim_end_matches('/');
        return Err(NoSePuede::Porque(t!("keep.own_git", path = ruta).into_owned()));
    }

    let mut ahora = mudanza.ahora()?;
    let (antes, se_queda) = match otra.and_then(|otra| otra.llevada.as_ref()) {
        Some(la_otra) => mudanza.saca(la_otra, &ahora)?,
        None => (ahora.guardado.clone(), vec![]),
    };
    let despues = mudanza.junta(&copia.base, &antes, &suya.guardado, &[&antes, &suya.guardado])?;
    let mut origenes = vec![Origen { carpeta: copia.raiz.clone(), hojas: suyas }];
    if let Some(otra) = otra {
        origenes.extend(mudanza.apartados(otra)?);
    }
    // Con un nombre, git no los tira al hacer limpieza: hacen falta para volver atrás.
    mudanza.git().texto(&["update-ref", &referencia(copia), &despues])?;
    let sigue_igual = || Ok(instantanea(&copia.raiz, conocido, "The copy as it was")?.arbol == suya.arbol);
    // De los que no se han podido leer allí tampoco se sabe cómo tienen que quedar aquí.
    ahora.sin_leer.extend(suya.sin_leer.iter().cloned());
    let fuera_de_git = Git::en(&copia.raiz).trozos(&IGNORADOS).unwrap_or_default();
    let llevada = Llevada {
        antes,
        despues: despues.clone(),
        habia: ahora.guardado.clone(),
        copia: suya.arbol.clone(),
        archivos: 0,
        sin: lo_que_falta(menos_lo_que_vino(copia, fuera_de_git).into_iter()),
        sin_leer: suya.sin_leer,
    };
    let hecho = Hecho {
        copia: copia.nombre().into(),
        llevada: Some(llevada),
        en_vez_de: otra.map(|otra| otra.nombre().into()),
        se_queda,
        habia: ahora.guardado.clone(),
    };
    let hecho = mudanza.cambia(&ahora, &despues, hecho, &origenes, sigue_igual)?;
    if let Some(otra) = otra {
        // Lo último que se hizo con la otra ya no vale.
        fs::remove_file(mudanza.el_de(otra).join(HECHO)).ok();
    }
    Ok(hecho)
}

/// Quita de la carpeta de verdad lo que se llevó de esa copia. Lo que se haya cambiado después en otro sitio se queda.
pub fn devuelve(copia: &Copia) -> Result<Hecho, NoSePuede> {
    let _turno = turno();
    let mudanza = Mudanza::de(copia, None)?;
    mudanza.recupera()?;
    let ahora = mudanza.ahora()?;
    let llevada = copia.llevada.as_ref().with_context(|| t!("keep.not_in_folder"))?;
    let (sin_ella, se_queda) = mudanza.saca(llevada, &ahora)?;
    let origenes: Vec<Origen> = mudanza.apartados(copia)?.into_iter().collect();
    let habia = ahora.guardado.clone();
    let hecho = Hecho { copia: copia.nombre().into(), llevada: None, en_vez_de: None, se_queda, habia };
    mudanza.cambia(&ahora, &sin_ella, hecho, &origenes, || Ok(true))
}

/// Lo que se encuentra al abrir kiri si se cerró mientras movía algo.
#[derive(Debug, Default, PartialEq)]
pub struct Repaso {
    /// Se quedó a mitad y la carpeta vuelve a estar como estaba. Aquí está lo que se estaba poniendo: la persona pudo
    /// cambiar algo entre medias.
    pub a_un_lado: Vec<PathBuf>,
    /// Acabó, pero no dio tiempo a apuntarlo.
    pub sin_apuntar: Vec<Hecho>,
}

pub fn recupera(proyecto: &Path) -> anyhow::Result<Repaso> {
    let _turno = turno();
    recupera_en(&sitios(proyecto)?)
}

/// Ya está en la lista de las copias: la próxima vez no hay que recordarlo.
pub fn ya_apuntado(proyecto: &Path, hecho: &Hecho) -> anyhow::Result<()> {
    let _turno = turno();
    let carpeta_git = sitios(proyecto)?.carpeta_git;
    for marca in MARCAS {
        let nota = carpeta_git.join(marca).join(&hecho.copia).join(HECHO);
        // Puede ser ya la de otra cosa que se haya hecho después.
        if matches!(lee_json::<Plan>(&nota), Lectura::Bien(plan) if plan.hecho.as_ref() == Some(hecho)) {
            insiste(5, || fs::remove_file(&nota))?;
        }
    }
    Ok(())
}

/// Lo que se tenía apuntado de ella para volver atrás. Lo llama quien ya tiene el turno.
pub(super) fn olvida(sitios: &Sitios, copia: &Copia) -> anyhow::Result<()> {
    // Si se quedó algo a mitad, ahí dentro está lo que había en la carpeta de verdad.
    recupera_en(sitios)?;
    let (git, referencia) = (Git::en(&sitios.raiz), referencia(copia));
    if git.texto(&["show-ref", "--verify", "--quiet", &referencia]).is_ok() {
        git.texto(&["update-ref", "-d", &referencia])?;
    }
    let suyo = lo_de(sitios, copia);
    for cosa in fs::read_dir(&suyo).into_iter().flatten().flatten().map(|una| una.path()) {
        if !es_rescatado(&cosa) {
            quita_lo_apartado(&cosa)?;
        }
    }
    // Si se rescató algo de un corte, se queda: puede ser lo único que hay de lo que hizo la persona.
    fs::remove_dir(&suyo).ok();
    Ok(())
}

/// Lo que se ha ido rescatando de los cortes.
pub(super) fn rescatado(suyo: &Path) -> Vec<PathBuf> {
    let cosas = fs::read_dir(suyo).into_iter().flatten().flatten().map(|una| una.path());
    cosas.filter(|cosa| es_rescatado(cosa)).collect()
}

fn es_rescatado(cosa: &Path) -> bool {
    cosa.file_name().is_some_and(|nombre| nombre.to_string_lossy().starts_with(CORTADO))
}

const CORTADO: &str = "cortado-";
/// El plan, cuando ya está hecho.
const HECHO: &str = "hecho.json";

fn referencia(copia: &Copia) -> String {
    format!("refs/{}/{}", copia.marca().unwrap_or(MARCA), copia.nombre())
}

/// Donde se prepara y se aparta: dentro de la carpeta de git, que no se ve y suele estar en el mismo disco.
pub(super) fn lo_de(sitios: &Sitios, copia: &Copia) -> PathBuf {
    en_git(&sitios.carpeta_git, copia)
}

fn en_git(carpeta_git: &Path, copia: &Copia) -> PathBuf {
    carpeta_git.join(copia.marca().unwrap_or(MARCA)).join(copia.nombre())
}

fn recupera_en(sitios: &Sitios) -> anyhow::Result<Repaso> {
    let mut repaso = Repaso::default();
    let todas = MARCAS.into_iter().filter_map(|marca| fs::read_dir(sitios.carpeta_git.join(marca)).ok()).flatten();
    for sitio in todas.filter_map(|una| Some(una.ok()?.path())) {
        let mudanza = Mudanza { raiz: sitios.raiz.clone(), sitio, conocidos: vec![] };
        if mudanza.vuelve()? {
            let aqui = mudanza.sitio.join(format!("{CORTADO}{}", crate::sistema::fecha_y_hora()));
            insiste(5, || fs::rename(mudanza.en_marcha(), &aqui))?;
            repaso.a_un_lado.push(aqui);
        }
        if let Lectura::Bien(Plan { hecho: Some(hecho), .. }) = lee_json(&mudanza.sitio.join(HECHO)) {
            mudanza.recoge(&hecho.habia);
            repaso.sin_apuntar.push(hecho);
        }
    }
    Ok(repaso)
}

/// Solo se usa con lo que hay dentro de `.git/kiri` (o `.git/lup`, de antes), que es de kiri.
fn quita_lo_apartado(cosa: &Path) -> anyhow::Result<()> {
    if cosa.exists() {
        let no_se_va = || t!("keep.cannot_remove", path = cosa.display()).into_owned();
        let quita = || if cosa.is_dir() { fs::remove_dir_all(cosa) } else { fs::remove_file(cosa) };
        insiste(5, quita).with_context(no_se_va)?;
    }
    Ok(())
}

/// Unos archivos tal como estaban en un disco, con sus finales de línea.
struct Origen {
    carpeta: PathBuf,
    hojas: HashMap<String, Hoja>,
}

/// Un archivo de la carpeta de verdad que hay que cambiar.
#[derive(Debug)]
struct Paso {
    ruta: String,
    /// Lo que hay y lo que tiene que haber, con el número de git. `None` es que no está.
    hay: Option<String>,
    habra: Option<String>,
}

/// Lo que se va a hacer, escrito antes de empezar.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Plan {
    /// Los que se apartan: los que cambian y los que se van.
    salen: Vec<String>,
    /// Los que se ponen: los que cambian y los nuevos.
    entran: Vec<String>,
    /// Las carpetas que hacen falta y no estaban, las de fuera primero.
    carpetas: Vec<String>,
    #[serde(default)]
    hecho: Option<Hecho>,
}

struct Mudanza {
    raiz: PathBuf,
    /// `…/.git/kiri/claude-3`
    sitio: PathBuf,
    /// Los guardados con lo que ya se sabe que hay en la carpeta. Se mira aunque git no lo siga: la IA puede haberlo
    /// puesto en un `.gitignore`, y no por eso falta.
    conocidos: Vec<String>,
}

impl Mudanza {
    fn de(copia: &Copia, otra: Option<&Copia>) -> anyhow::Result<Self> {
        let sitios = sitios(&copia.proyecto).with_context(|| t!("keep.git_cannot_find", path = copia.proyecto.display()))?;
        let disco = |ruta: &Path| ruta.components().next().map(|trozo| trozo.as_os_str().to_ascii_lowercase());
        let mismo = disco(&sitios.raiz) == disco(&sitios.carpeta_git);
        anyhow::ensure!(mismo, t!("keep.other_disk").into_owned());
        let llevadas = [Some(copia), otra].into_iter().flatten().filter_map(|una| una.llevada.as_ref());
        let conocidos = llevadas.map(|una| una.despues.clone()).chain([copia.base.clone()]).collect();
        Ok(Self { sitio: lo_de(&sitios, copia), raiz: sitios.raiz, conocidos })
    }

    fn git(&self) -> Git<'_> {
        Git::en(&self.raiz)
    }

    /// Lo mismo que `sitio`, pero de otra copia: puede ser de cuando esto se llamaba Lup.
    fn el_de(&self, copia: &Copia) -> PathBuf {
        self.sitio.ancestors().nth(2).map_or_else(PathBuf::new, |carpeta_git| en_git(carpeta_git, copia))
    }

    fn en_marcha(&self) -> PathBuf {
        self.sitio.join("en-marcha")
    }

    fn plan(&self) -> PathBuf {
        self.en_marcha().join("plan.json")
    }

    /// Está hecho. Lo que había se queda apartado hasta que se quite la copia; si no se puede, sigue estando en git.
    fn recoge(&self, habia: &str) {
        let (de, a) = (self.en_marcha().join("apartado"), apartado(&self.sitio, habia));
        if de.is_dir() && quita_lo_apartado(&a).is_ok() {
            insiste(5, || fs::rename(&de, &a)).ok();
        }
        quita_lo_apartado(&self.en_marcha()).ok();
    }

    fn ahora(&self) -> Result<Instantanea, NoSePuede> {
        if repo::mira(&self.raiz)?.traba.is_some() {
            return Err(NoSePuede::Porque(t!("keep.half_merged").into_owned()));
        }
        Ok(instantanea(&self.raiz, &self.conocidos, "The folder as it was")?)
    }

    fn recupera(&self) -> Result<(), NoSePuede> {
        recupera_en(&sitios(&self.raiz)?).map(drop).map_err(|error| NoSePuede::AMedias(error.to_string()))
    }

    /// Cómo quedaría la carpeta sin los cambios que se llevaron, y lo que se ha cambiado después, que se queda.
    fn saca(&self, llevada: &Llevada, ahora: &Instantanea) -> Result<(String, Vec<String>), NoSePuede> {
        let sin_ella = self.junta(&llevada.despues, &ahora.guardado, &llevada.antes, &[&ahora.guardado])?;
        let orden = ["diff-tree", "-r", "-z", "--name-only", "--no-renames", &llevada.antes, &sin_ella];
        let se_queda = self.git().trozos(&orden)?;
        Ok((sin_ella, se_queda))
    }

    /// Junta lo que va de `base` a `suyo` con `nuestro`. No toca ningún archivo.
    fn junta(&self, base: &str, nuestro: &str, suyo: &str, detras_de: &[&str]) -> Result<String, NoSePuede> {
        let base = format!("--merge-base={base}");
        // Si una carpeta ha cambiado de nombre, git supone que lo nuevo de dentro quería ir a la nueva, y choca.
        let en_su_sitio = ["-c", "merge.directoryRenames=false"];
        let junta = ["merge-tree", "--write-tree", "-z", "--name-only", "--no-messages", &base, nuestro, suyo];
        let orden = [&en_su_sitio[..], &junta].concat();
        let salida = repo::lanza(&mut self.git().orden(&orden), b"").map_err(anyhow::Error::from)?;
        match salida.status.code() {
            Some(0) => {
                let arbol = en_trozos(&salida.stdout).into_iter().next().with_context(|| t!("keep.no_result"))?;
                let padres: Vec<String> = detras_de.iter().map(ToString::to_string).collect();
                Ok(guarda(self.git(), &arbol, &padres, "The folder as it ends up")?)
            }
            Some(1) => Err(NoSePuede::Chocan(en_trozos(&salida.stdout).into_iter().skip(1).collect())),
            Some(129) => Err(NoSePuede::Porque(t!("keep.old_git").into_owned())),
            _ => Err(repo::bien(salida).err().with_context(|| t!("keep.git_silent"))?.into()),
        }
    }

    /// Los archivos que se apartaron al llevar una copia, si aún están.
    fn apartados(&self, copia: &Copia) -> anyhow::Result<Option<Origen>> {
        let Some(llevada) = &copia.llevada else { return Ok(None) };
        let carpeta = apartado(&self.el_de(copia), &llevada.habia);
        Ok(if carpeta.is_dir() { Some(Origen { carpeta, hojas: hojas(self.git(), &llevada.habia)? }) } else { None })
    }

    /// Deja los archivos de la carpeta como en `quiere`, y escrito lo que se ha `hecho`.
    fn cambia(
        &self,
        ahora: &Instantanea,
        quiere: &str,
        mut hecho: Hecho,
        origenes: &[Origen],
        sigue_igual: impl Fn() -> anyhow::Result<bool>,
    ) -> Result<Hecho, NoSePuede> {
        let pasos = self.pasos(&ahora.arbol, quiere)?;
        // Git goes through a junction as through any folder of the project. Nothing is moved through one, so with one step
        // behind a link nothing at all is done.
        let linked = || pasos.iter().find(|paso| behind_a_link(&dentro(&self.raiz, &paso.ruta), &self.raiz));
        if let Some(paso) = linked() {
            return Err(NoSePuede::Porque(t!("keep.behind_link", path = paso.ruta).into_owned()));
        }
        if let Some(paso) = pasos.iter().find(|paso| ahora.sin_leer.contains(&paso.ruta)) {
            return Err(NoSePuede::Porque(t!("keep.unreadable", path = paso.ruta).into_owned()));
        }
        let estorban = self.lo_que_estorba(&pasos);
        if !estorban.is_empty() {
            return Err(NoSePuede::Chocan(estorban));
        }
        if let Some(llevada) = &mut hecho.llevada {
            llevada.archivos = pasos.len();
        }
        let plan = Plan { hecho: Some(hecho.clone()), ..self.planea(&pasos) };
        quita_lo_apartado(&self.en_marcha())?;
        let cambiado = self.prepara(&pasos, origenes).and_then(|()| {
            // De cuándo es cada uno, antes de comprobar que todo sigue igual: si cambia después, se nota al apartarlo.
            let sello = |ruta: &String| Sello::de(&dentro(&self.raiz, ruta));
            let sellos = plan.salen.iter().filter_map(|ruta| Some((ruta, sello(ruta)?)));
            let sellos: HashMap<&String, Sello> = sellos.collect();
            let otra_vez = || instantanea(&self.raiz, &self.conocidos, "The folder as it was");
            let igual = sigue_igual()? && otra_vez()?.arbol == ahora.arbol && linked().is_none();
            anyhow::ensure!(igual, t!("keep.changed_meanwhile").into_owned());
            escribe_json(&self.plan(), &plan)?;
            self.ejecuta(&plan, &sellos)?;
            // Sin el plan en su sitio ya no se vuelve atrás: está hecho.
            Ok(insiste(5, || fs::rename(self.plan(), self.sitio.join(HECHO)))?)
        });
        if let Err(error) = cambiado {
            self.vuelve().map_err(|ademas| NoSePuede::AMedias(format!("{error:#}. {ademas:#}")))?;
            quita_lo_apartado(&self.en_marcha()).ok();
            return Err(error.into());
        }
        self.recoge(&ahora.guardado);
        Ok(hecho)
    }

    fn pasos(&self, ahora: &str, quiere: &str) -> Result<Vec<Paso>, NoSePuede> {
        let trozos = self.git().trozos(&["diff-tree", "-r", "-z", "--no-renames", "--raw", ahora, quiere])?;
        let mut pasos = vec![];
        for par in trozos.chunks(2) {
            // «:100644 100644 0ff3bbb 4c49bd7 M» y la ruta.
            let [ficha, ruta] = par else { continue };
            let datos: Vec<&str> = ficha.trim_start_matches(':').split(' ').collect();
            let [de, a, hay, habra, _] = datos[..] else { continue };
            if [de, a].iter().any(|modo| !modo.starts_with("100") && *modo != "000000") {
                return Err(NoSePuede::Porque(t!("keep.link", path = ruta).into_owned()));
            }
            let si_esta = |modo: &str, lleva: &str| (modo != "000000").then(|| lleva.to_string());
            pasos.push(Paso { ruta: ruta.clone(), hay: si_esta(de, hay), habra: si_esta(a, habra) });
        }
        // Si solo cambia el permiso de ejecutar, en Windows no hay nada que hacer.
        pasos.retain(|paso| paso.hay != paso.habra);
        Ok(pasos)
    }

    /// Donde tiene que ir uno nuevo ya hay algo que git no sigue, como un archivo de claves: tampoco se pisa.
    fn lo_que_estorba(&self, pasos: &[Paso]) -> Vec<String> {
        let se_van = pasos.iter().filter(|paso| paso.habra.is_none()).map(|paso| paso.ruta.to_lowercase());
        let se_van: HashSet<String> = se_van.collect();
        let es_su_carpeta = |ruta: &str, otra: &str| otra.strip_prefix(ruta).is_some_and(|r| r.starts_with('/'));
        pasos
            .iter()
            .filter(|paso| paso.hay.is_none())
            .filter(|paso| {
                let llano = paso.ruta.to_lowercase();
                let se_quita = se_van.contains(&llano) || se_van.iter().any(|otra| es_su_carpeta(&llano, otra));
                !se_quita && dentro(&self.raiz, &paso.ruta).symlink_metadata().is_ok()
            })
            .map(|paso| paso.ruta.clone())
            .collect()
    }

    fn planea(&self, pasos: &[Paso]) -> Plan {
        let rutas = |cuales: fn(&&Paso) -> bool| pasos.iter().filter(cuales).map(|paso| paso.ruta.clone()).collect();
        let salen: Vec<String> = rutas(|paso| paso.hay.is_some());
        let entran: Vec<String> = rutas(|paso| paso.habra.is_some());
        let mut carpetas: Vec<String> = entran
            .iter()
            .flat_map(|ruta| ruta.match_indices('/').map(|(ix, _)| ruta[..ix].to_string()))
            .filter(|carpeta| !dentro(&self.raiz, carpeta).is_dir())
            .collect();
        carpetas.sort_unstable();
        carpetas.dedup();
        Plan { salen, entran, carpetas, hecho: None }
    }

    /// Escribe aparte todos los que entran. Hasta aquí la carpeta de verdad no se ha tocado.
    fn prepara(&self, pasos: &[Paso], origenes: &[Origen]) -> anyhow::Result<()> {
        let nuevos = self.en_marcha().join("nuevo");
        fs::create_dir_all(&nuevos)?;
        for (paso, habra) in pasos.iter().filter_map(|paso| Some((paso, paso.habra.as_ref()?))) {
            // Tal como está en la copia, letra por letra; y si se ha juntado con lo de aquí, como lo escribe git.
            let igual = origenes
                .iter()
                .filter(|origen| origen.hojas.get(&paso.ruta).is_some_and(|hoja| hoja.lleva == *habra))
                .map(|origen| dentro(&origen.carpeta, &paso.ruta))
                .find(|ruta| ruta.is_file());
            let datos = match igual {
                Some(igual) => fs::read(igual).with_context(|| t!("keep.not_read", path = paso.ruta))?,
                None => self.como_estaba_escrito(paso, habra)?,
            };
            // Escrito de nuevo, y no copiado, tiene la hora de ahora: los programas que vigilan los archivos lo notan.
            let destino = dentro(&nuevos, &paso.ruta);
            fs::create_dir_all(destino.parent().with_context(|| t!("keep.no_folder"))?)?;
            fs::write(&destino, datos).with_context(|| t!("keep.not_prepared", path = paso.ruta))?;
        }
        Ok(())
    }

    /// Git guarda los finales de línea a su manera. Si el que hay en la carpeta está como en git, el nuevo también.
    fn como_estaba_escrito(&self, paso: &Paso, lleva: &str) -> anyhow::Result<Vec<u8>> {
        let git = self.git();
        let en_git = paso.hay.as_ref().and_then(|hay| git.texto(&["cat-file", "-s", hay]).ok()?.parse::<u64>().ok());
        let en_el_disco = dentro(&self.raiz, &paso.ruta).metadata().ok().map(|datos| datos.len());
        if en_git.is_some() && en_git == en_el_disco {
            git.bruto(&["cat-file", "blob", lleva], b"")
        } else {
            git.bruto(&["cat-file", "--filters", &format!("--path={}", paso.ruta), lleva], b"")
        }
    }

    fn ejecuta(&self, plan: &Plan, sellos: &HashMap<&String, Sello>) -> anyhow::Result<()> {
        let (aparte, nuevos) = (self.en_marcha().join("apartado"), self.en_marcha().join("nuevo"));
        let aparta = |ruta: &String| {
            let (hay, apartado) = (dentro(&self.raiz, ruta), dentro(&aparte, ruta));
            mueve(&hay, &apartado).with_context(|| t!("keep.not_changed", path = ruta))?;
            anyhow::ensure!(Sello::de(&apartado).as_ref() == sellos.get(ruta), t!("keep.just_changed", path = ruta).into_owned());
            anyhow::Ok(())
        };
        let entran: HashSet<&String> = plan.entran.iter().collect();
        for ruta in plan.salen.iter().filter(|ruta| !entran.contains(ruta)) {
            aparta(ruta)?;
            quita_las_vacias(&self.raiz, ruta);
        }
        let salen: HashSet<&String> = plan.salen.iter().collect();
        for ruta in &plan.entran {
            if salen.contains(ruta) {
                aparta(ruta)?;
            }
            let destino = dentro(&self.raiz, ruta);
            // Cambiar el nombre a un archivo borra al que ya se llame así.
            anyhow::ensure!(destino.symlink_metadata().is_err(), t!("keep.appeared", path = ruta).into_owned());
            mueve(&dentro(&nuevos, ruta), &destino).with_context(|| t!("keep.not_written", path = ruta))?;
        }
        Ok(())
    }

    /// Si hay algo a mitad, deja la carpeta como estaba. Devuelve si hacía falta.
    fn vuelve(&self) -> anyhow::Result<bool> {
        let plan = match lee_json::<Plan>(&self.plan()) {
            Lectura::Bien(plan) => plan,
            Lectura::NoHay => return Ok(false),
            Lectura::Rota(ruta) => anyhow::bail!(t!("keep.not_understood", path = ruta.display()).into_owned()),
            Lectura::Cogida(error) => anyhow::bail!(t!("keep.cannot_read", path = self.plan().display(), error = error).into_owned()),
        };
        let (aparte, nuevos) = (self.en_marcha().join("apartado"), self.en_marcha().join("nuevo"));
        let mut faltan = vec![];
        // A folder may be a link by now: nothing is moved or removed through it. It is said, and left for another time.
        let linked = |path: &Path| behind_a_link(path, &self.raiz);
        for ruta in plan.entran.iter().rev() {
            let (hay, nuevo) = (dentro(&self.raiz, ruta), dentro(&nuevos, ruta));
            // Si ya no está entre los nuevos, es el que hay en la carpeta. Pero si el de antes no se ha llegado a
            // apartar, el que hay es ese: el nuevo se lo habrá llevado un antivirus.
            let es_el_nuevo = !nuevo.exists() && (!plan.salen.contains(ruta) || dentro(&aparte, ruta).exists());
            if es_el_nuevo && (linked(&hay) || (hay.exists() && mueve(&hay, &nuevo).is_err())) {
                faltan.push(ruta.clone());
            }
        }
        // Las de dentro primero, y solo si están vacías.
        for carpeta in plan.carpetas.iter().rev() {
            let folder = dentro(&self.raiz, carpeta);
            if !linked(&folder) {
                fs::remove_dir(folder).ok();
            }
        }
        for ruta in &plan.salen {
            let (hay, apartado) = (dentro(&self.raiz, ruta), dentro(&aparte, ruta));
            if apartado.exists() && (linked(&hay) || hay.exists() || mueve(&apartado, &hay).is_err()) {
                faltan.push(ruta.clone());
            }
        }
        faltan.dedup();
        let (donde, cuales) = (aparte.display(), faltan.join(", "));
        anyhow::ensure!(faltan.is_empty(), t!("keep.not_put_back", files = cuales, folder = donde).into_owned());
        insiste(5, || fs::remove_file(self.plan()))?;
        Ok(true)
    }
}

/// Donde se quedan los que había al llevar los cambios de una copia.
fn apartado(sitio: &Path, habia: &str) -> PathBuf {
    sitio.join(format!("antes-{}", &habia[..habia.len().min(12)]))
}

/// De cuándo es un archivo y cuánto pesa: si cambia, alguien ha escrito en él.
#[derive(Debug, PartialEq)]
struct Sello(u64, SystemTime);

impl Sello {
    fn de(ruta: &Path) -> Option<Self> {
        let datos = ruta.symlink_metadata().ok()?;
        Some(Self(datos.len(), datos.modified().ok()?))
    }
}

/// Dentro del mismo disco es cambiarle el nombre: o está en un sitio o en el otro.
fn mueve(de: &Path, a: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(a.parent().with_context(|| t!("keep.no_folder"))?)?;
    Ok(insiste(8, || fs::rename(de, a))?)
}

/// Como git: si al irse un archivo su carpeta se queda sin nada, se va con él.
fn quita_las_vacias(raiz: &Path, ruta: &str) {
    let mut carpeta = ruta;
    while let Some((fuera, _)) = carpeta.rsplit_once('/') {
        let folder = dentro(raiz, fuera);
        // A link is the person's, and what is under it is somewhere else.
        if behind_a_link(&folder, raiz) || fs::remove_dir(folder).is_err() {
            return;
        }
        carpeta = fuera;
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Una carpeta con un cambio dejado a mitad, como si kiri se hubiera cerrado ahí.
    fn a_mitad(nombre: &str) -> (repo::pruebas::Carpeta, Mudanza) {
        let base = repo::pruebas::repo_de_usar_y_tirar(nombre);
        for (ruta, texto) in [("cambia.txt", "antes"), ("se va.txt", "sigo"), ("quieto.txt", "igual")] {
            repo::pruebas::pon(&base, ruta, texto);
        }
        let mudanza =
            Mudanza { raiz: base.to_path_buf(), sitio: base.join(".git/kiri/claude-1"), conocidos: vec![] };
        let nuevos = mudanza.en_marcha().join("nuevo");
        repo::pruebas::pon(&nuevos, "cambia.txt", "después");
        repo::pruebas::pon(&nuevos, "nueva/dentro/hola.txt", "hola");
        let plan = Plan {
            salen: vec!["cambia.txt".into(), "se va.txt".into()],
            entran: vec!["cambia.txt".into(), "nueva/dentro/hola.txt".into()],
            carpetas: vec!["nueva".into(), "nueva/dentro".into()],
            hecho: None,
        };
        escribe_json(&mudanza.plan(), &plan).unwrap();
        (base, mudanza)
    }

    fn como_al_principio(base: &Path) {
        let lee = |ruta: &str| fs::read_to_string(base.join(ruta)).unwrap();
        assert_eq!([lee("cambia.txt"), lee("se va.txt"), lee("quieto.txt")], ["antes", "sigo", "igual"]);
        assert!(!base.join("nueva").exists());
    }

    /// Da igual en qué momento se corte: siempre se vuelve a lo que había.
    #[test]
    fn vuelve_atras_desde_cualquier_punto() {
        for hasta in 0..=5 {
            let (base, mudanza) = a_mitad(&format!("mitad-{hasta}"));
            let (aparte, nuevos) = (mudanza.en_marcha().join("apartado"), mudanza.en_marcha().join("nuevo"));
            let hechos: [(PathBuf, PathBuf); 4] = [
                (base.join("se va.txt"), aparte.join("se va.txt")),
                (base.join("cambia.txt"), aparte.join("cambia.txt")),
                (nuevos.join("cambia.txt"), base.join("cambia.txt")),
                (nuevos.join("nueva/dentro/hola.txt"), base.join("nueva/dentro/hola.txt")),
            ];
            hechos.iter().take(hasta).for_each(|(de, a)| mueve(de, a).unwrap());
            let aqui = recupera(&base).unwrap().a_un_lado.pop().expect("había algo a mitad");
            como_al_principio(&base);
            assert!(!mudanza.en_marcha().exists());
            // Lo que se estaba poniendo no se tira: alguien pudo cambiarlo entre medias.
            assert_eq!(fs::read_to_string(aqui.join("nuevo/cambia.txt")).unwrap(), "después");
            assert_eq!(recupera(&base).unwrap(), Repaso::default());
        }
    }

    /// Si falta uno de los nuevos y no se había llegado a él, el que hay en la carpeta es el de la persona.
    #[test]
    fn si_desaparece_uno_nuevo_no_se_lleva_el_de_verdad() {
        let (base, mudanza) = a_mitad("mitad-antivirus");
        fs::remove_file(mudanza.en_marcha().join("nuevo/cambia.txt")).unwrap();
        recupera(&base).unwrap();
        como_al_principio(&base);
    }

    /// Si un archivo no se deja devolver, se dice cuál y dónde está, y no se olvida.
    #[test]
    fn si_no_puede_volver_lo_dice_y_lo_guarda() {
        let (base, mudanza) = a_mitad("mitad-cogida");
        mueve(&base.join("se va.txt"), &mudanza.en_marcha().join("apartado/se va.txt")).unwrap();
        // Mientras tanto alguien ha puesto otro con ese nombre: tampoco se le pisa.
        repo::pruebas::pon(&base, "se va.txt", "otro");
        let error = recupera(&base).unwrap_err().to_string();
        assert!(error.contains("se va.txt") && error.contains("apartado"), "{error}");
        assert_eq!(fs::read_to_string(base.join("se va.txt")).unwrap(), "otro");
        fs::remove_file(base.join("se va.txt")).unwrap();
        recupera(&base).unwrap();
        como_al_principio(&base);
    }

    /// A junction, taken away with `remove_dir` before the folders go.
    fn junction(link: &Path, to: &Path) {
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link).arg(to).output().unwrap();
        assert!(made.status.success(), "{made:?}");
    }

    /// kiri closed halfway and, by the time it opens, a folder is a link: nothing is moved through it, and what was set
    /// aside is kept.
    #[test]
    fn going_back_from_halfway_does_not_go_through_a_folder_that_is_now_a_link() {
        let base = repo::pruebas::repo_de_usar_y_tirar("mitad-link");
        let outside = repo::pruebas::Carpeta::nueva("mitad-link-outside");
        let mudanza = Mudanza { raiz: base.to_path_buf(), sitio: base.join(".git/kiri/claude-1"), conocidos: vec![] };
        let aside = mudanza.en_marcha().join("apartado");
        repo::pruebas::pon(&aside, "web/a.txt", "before");
        repo::pruebas::pon(&outside, "new.txt", "theirs");
        let plan = Plan {
            salen: vec!["web/a.txt".into()],
            entran: vec!["web/new.txt".into()],
            carpetas: vec!["web".into()],
            hecho: None,
        };
        escribe_json(&mudanza.plan(), &plan).unwrap();
        junction(&base.join("web"), &outside);
        let said = mudanza.vuelve().map_err(|error| error.to_string());
        let still_a_link = base.join("web").symlink_metadata().is_ok_and(|about| about.is_symlink());
        let there: Vec<_> = fs::read_dir(&*outside).unwrap().map(|one| one.unwrap().file_name()).collect();
        fs::remove_dir(base.join("web")).ok();
        assert!(still_a_link, "the link was taken away");
        assert_eq!(there, ["new.txt"]);
        assert!(said.is_err_and(|why| why.contains("web/a.txt")));
        assert_eq!(fs::read_to_string(aside.join("web/a.txt")).unwrap(), "before");
        assert!(mudanza.plan().exists(), "it is tried again next time");
    }

    #[test]
    fn a_folder_left_empty_that_is_a_link_stays() {
        let base = repo::pruebas::Carpeta::nueva("empty-link");
        let outside = repo::pruebas::Carpeta::nueva("empty-link-outside");
        fs::create_dir_all(outside.join("sub")).unwrap();
        junction(&base.join("web"), &outside);
        quita_las_vacias(&base, "web/sub/gone.txt");
        let behind = outside.join("sub").is_dir();
        quita_las_vacias(&base, "web/gone.txt");
        let link = base.join("web").symlink_metadata().is_ok();
        fs::remove_dir(base.join("web")).ok();
        assert!(behind, "an empty folder behind the link was removed");
        assert!(link, "the link was removed");
    }
}
