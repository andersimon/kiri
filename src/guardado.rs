//! Lo que kiri recuerda de una vez para otra: proyectos, hilos, ventana y gustos.
//!
//! Va en `%APPDATA%\kiri`. Ahí no hay claves ni cuentas: las cuentas las guarda cada IA por su lado, y las claves,
//! Windows (`claves/almacen.rs`).
//!
//! Nada se escribe encima de algo que no se haya podido leer: lo roto se aparta con otro nombre y lo
//! que Windows no deja leer no se toca en toda la sesión.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use rust_i18n::t;
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::ayuda::Ayuda;
use crate::charla::Pieza;
use crate::claves::Proveedor;
use crate::handoff::History;
use crate::handoff::when::Setting;
use crate::ias::Ia;
use crate::lleno::{Lleno, Tope};
use crate::pestanas::Juntos;
use crate::sistema;
use crate::tray::OnClose;
use crate::crew;
use crate::updates;
use crate::ventana::Ventana;
use crate::volver::{Corte, Tramo, Vuelta, los_de_antes};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memoria {
    #[serde(deserialize_with = "si_se_conoce")]
    pub tema: Tema,
    /// How the chassis behind the plates is finished. Only a file from before there was one to choose lacks it: that is
    /// how `open_in_atlantic` knows it.
    #[serde(default, deserialize_with = "a_finish", skip_serializing_if = "Option::is_none")]
    pub finish: Option<Finish>,
    pub letra: f32,
    #[serde(deserialize_with = "los_conocidos")]
    pub proyectos: Vec<PathBuf>,
    pub proyecto: Option<PathBuf>,
    #[serde(deserialize_with = "los_conocidos")]
    pub hilos: Vec<HiloGuardado>,
    /// The highest number a thread has had. It is not used again once that one is gone: what is noted under it
    /// (`memory/`, `.kiri/handoff/`) would pass for the new one's.
    pub last_thread: u64,
    #[serde(deserialize_with = "columna_a_columna")]
    pub mesa: Vec<Vec<HuecoGuardado>>,
    /// De los huecos con varios archivos, todos los que tienen: en la mesa va solo el que se ve.
    #[serde(deserialize_with = "los_conocidos")]
    pub pestanas: Vec<Juntos>,
    #[serde(deserialize_with = "los_conocidos")]
    pub preferidas: Vec<Ia>,
    #[serde(deserialize_with = "los_conocidos")]
    pub gustos: Vec<Gusto>,
    pub modo: String,
    /// Desde qué tanto por ciento avisa de que un chat se llena.
    #[serde(deserialize_with = "si_se_conoce")]
    pub avisa_al: Tope,
    /// Whether a chat that fills up is given a fresh context, and from how full.
    #[serde(deserialize_with = "si_se_conoce")]
    pub refresh: Setting,
    /// Lo que kiri hace solo, si se le ha dicho.
    pub ayuda: Ayuda,
    /// Los proveedores a los que se va con una clave. Cada clave, en el Administrador de credenciales de Windows.
    #[serde(deserialize_with = "los_conocidos")]
    pub proveedores: Vec<Proveedor>,
    /// Lo mismo que el de un hilo, pero de lo que aún no se había empezado.
    pub borrador: String,
    pub lateral: bool,
    /// Of each turn, only what was asked and what came of it.
    pub focus_view: bool,
    /// Whether the Discord profile shows that kiri is in use. Off until chosen: 0.4.0 saved `discord: true` for everyone
    /// without asking, so that name is not read.
    pub show_in_discord: bool,
    /// Whether the studio may buy from kie.ai, which resells without saying that it may. Off until chosen.
    pub studio_gateway: bool,
    /// Opt-in defensive Docker localhost bridge allowing `decepticon mcp serve` to reach `host.docker.internal:KIRI_PORT` only.
    #[serde(default)]
    pub decepticon_docker_host: bool,
    /// La última vez que se empezó con varias se quitó lo de darle a cada una su copia del proyecto.
    pub sin_copias: bool,
    /// Los proyectos en los que cada copia lleva sus archivos de claves.
    pub con_claves: Vec<PathBuf>,
    /// What the close button does.
    #[serde(deserialize_with = "si_se_conoce")]
    pub on_close: OnClose,
    /// Whether it has been said once that kiri goes on in the notification area.
    pub told_of_tray: bool,
    /// How kiri is kept up to date, and what it has found.
    #[serde(deserialize_with = "si_se_conoce")]
    pub updates: updates::Saved,
    #[serde(deserialize_with = "si_se_conoce")]
    pub ventana: Option<Ventana>,
    /// The agent crew: who does each role.
    #[serde(deserialize_with = "si_se_conoce")]
    pub crew: crew::Crew,
    /// Default named Claude account per project path. Kept in kiri's own settings, never in `<project>/.kiri/`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub project_accounts: std::collections::BTreeMap<String, String>,
}

impl Memoria {
    pub fn finish(&self) -> Finish {
        self.finish.unwrap_or_default()
    }

    /// A number no thread has or has had. `saved` is the highest with a saved chat.
    pub fn next_thread(&self, saved: u64) -> u64 {
        let open = self.hilos.iter().map(|hilo| hilo.id).max().unwrap_or(0);
        open.max(saved).max(self.last_thread) + 1
    }

    pub fn forget_thread(&mut self, id: u64) {
        self.last_thread = self.last_thread.max(id);
        self.hilos.retain(|hilo| hilo.id != id);
    }

    /// The default named Claude account of a project, kept in kiri's settings and never in the repo.
    pub fn project_account(&self, project: &Path) -> Option<String> {
        self.project_accounts.get(&project.to_string_lossy().into_owned()).filter(|a| !a.trim().is_empty()).cloned()
    }

    /// Sets or clears the default named Claude account of a project.
    pub fn set_project_account(&mut self, project: &Path, account: Option<&str>) {
        let key = project.to_string_lossy().into_owned();
        match account.map(str::trim).filter(|a| !a.is_empty()) {
            Some(account) => {
                self.project_accounts.insert(key, account.to_string());
            }
            None => {
                self.project_accounts.remove(&key);
            }
        }
    }
}

impl Default for Memoria {
    fn default() -> Self {
        Self {
            tema: Tema::Atlantic,
            finish: Some(Finish::Silk),
            letra: 15.,
            proyectos: vec![],
            proyecto: None,
            hilos: vec![],
            last_thread: 0,
            mesa: vec![],
            pestanas: vec![],
            preferidas: vec![Ia::Claude],
            gustos: vec![],
            modo: "default".into(),
            avisa_al: Tope::default(),
            refresh: Setting::default(),
            ayuda: Ayuda::default(),
            proveedores: vec![],
            borrador: String::new(),
            lateral: true,
            focus_view: false,
            show_in_discord: false,
            studio_gateway: false,
            decepticon_docker_host: false,
            sin_copias: false,
            con_claves: vec![],
            on_close: OnClose::default(),
            told_of_tray: false,
            updates: updates::Saved::default(),
            ventana: None,
            crew: Default::default(),
            project_accounts: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tema {
    /// Atlantic Night.
    #[default]
    Atlantic,
    /// Tetsu. It is saved by the name it had when it was the only dark theme.
    Negro,
    /// Washi.
    Blanco,
    Sistema,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Finish {
    /// A gradient, a soft light and a grain.
    #[default]
    Silk,
    /// Only the grain.
    Grain,
    /// The flat color.
    Clean,
}

/// One that is there and is not understood is still there: it counts as the usual one.
fn a_finish<'de, D: Deserializer<'de>>(lee: D) -> Result<Option<Finish>, D::Error> {
    Ok(Some(si_se_conoce(lee)?))
}

/// A file from before there was a finish to choose says `Negro` for everyone, also for who never chose a theme: it opens
/// in Atlantic, once. With a finish written, `Negro` is Tetsu, chosen.
fn open_in_atlantic(memoria: &mut Memoria) {
    if memoria.finish.is_none() {
        if memoria.tema == Tema::Negro {
            memoria.tema = Tema::Atlantic;
        }
        memoria.finish = Some(Finish::default());
    }
}

/// Con qué modelo se usa una IA y cuánto piensa. Lo que va vacío es lo suyo de siempre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gusto {
    pub ia: Ia,
    #[serde(default)]
    pub modelo: Option<String>,
    #[serde(default)]
    pub esfuerzo: Option<String>,
    /// De qué proveedor es la clave con la que se paga. Sin nada, la cuenta de la persona. La clave no está aquí.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clave_de: Option<String>,
}

impl Gusto {
    pub fn de_serie(ia: Ia) -> Self {
        Self { ia, modelo: None, esfuerzo: None, clave_de: None }
    }

    /// El que haya apuntado de esa IA, si alguna vez se ha elegido algo.
    pub fn de(ia: Ia, gustos: &[Self]) -> Self {
        gustos.iter().find(|gusto| gusto.ia == ia).cloned().unwrap_or_else(|| Self::de_serie(ia))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HiloGuardado {
    pub id: u64,
    pub ia: Ia,
    pub proyecto: PathBuf,
    /// Con lo que la IA reconoce la conversación al retomarla.
    pub sesion: Option<String>,
    pub titulo: String,
    #[serde(default)]
    pub titulo_a_mano: bool,
    /// Los mensajes que se le han escrito, y los que llevaba cuando kiri le puso el título.
    #[serde(default, skip_serializing_if = "es_cero")]
    pub mensajes: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub titulado: Option<usize>,
    pub modelo: Option<String>,
    #[serde(default)]
    pub esfuerzo: Option<String>,
    /// Lo mismo que en `Gusto`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clave_de: Option<String>,
    pub modo: String,
    /// Segundos desde 1970 de lo último que pasó.
    pub cuando: u64,
    /// Lo que se estaba escribiendo cuando se cerró kiri.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub borrador: String,
    /// Las conversaciones de Claude que ha habido aquí antes, de la más vieja a la más nueva: solo para seguir
    /// enseñándolas.
    #[serde(default, alias = "anterior", deserialize_with = "los_de_antes", skip_serializing_if = "Vec::is_empty")]
    pub antes: Vec<Tramo>,
    /// Por dónde se ha cortado la de ahora, si se ha vuelto a un mensaje de antes y aún no se ha mandado nada.
    #[serde(default, deserialize_with = "si_se_conoce", skip_serializing_if = "Option::is_none")]
    pub corte: Option<Corte>,
    /// Cómo estaba antes de cada una de esas veces, para deshacerlas.
    #[serde(default, deserialize_with = "los_conocidos", skip_serializing_if = "Vec::is_empty")]
    pub vueltas: Vec<Vuelta>,
    /// Cuánto llevaba lleno la última vez que lo dijo.
    #[serde(default, deserialize_with = "si_se_conoce", skip_serializing_if = "Option::is_none")]
    pub lleno: Option<Lleno>,
    /// Dónde trabaja ahora, si la IA aún no lo sabe: lo que hay que decirle con el próximo mensaje.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mudado: Option<String>,
    /// The session of now was cut from one that is read before it: it shows from this message on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown_from: Option<String>,
    /// How its context refreshes stand.
    #[serde(default, deserialize_with = "si_se_conoce", skip_serializing_if = "History::is_empty")]
    pub handoff: History,
    /// The one folder of the project this chat may change, if the person has locked it: from the project, with forward
    /// slashes, so that it holds when the chat moves to a copy of it.
    #[serde(default, deserialize_with = "si_se_conoce", skip_serializing_if = "Option::is_none")]
    pub lock: Option<String>,
    /// For the chat of a role of the crew: whom it hangs from.
    #[serde(default, deserialize_with = "si_se_conoce", skip_serializing_if = "Option::is_none")]
    pub crew: Option<crew::Hang>,
    /// What roles this chat asked have answered, waiting to go in front of the person's next message.
    #[serde(default, deserialize_with = "si_se_conoce", skip_serializing_if = "Vec::is_empty")]
    pub crew_results: Vec<String>,
    /// The role picked in the composer, or Auto when absent.
    #[serde(default, deserialize_with = "si_se_conoce", skip_serializing_if = "Option::is_none")]
    pub route: Option<crew::Role>,
    /// Whether an AI turn finished while this thread was not actively viewed at the bottom.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unread: bool,
    /// Named Claude account (a profile with its own `CLAUDE_CONFIG_DIR`). None or "default" is the standard one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Until when the chat still has to carry on by itself after a plan limit reset, across restarts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_resume: Option<u64>,
    /// The one-shot carry-on after that reset has already been sent: never send it twice.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub limit_resume_sent: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum HuecoGuardado {
    Hilo(u64),
    Archivo(PathBuf),
    Cambios(PathBuf),
    Studio(PathBuf),
}

/// Lo que haya puesto otra versión de kiri y esta no entienda se queda como de fábrica.
pub(crate) fn si_se_conoce<'de, D: Deserializer<'de>, T: Default + DeserializeOwned>(lee: D) -> Result<T, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(lee)?).unwrap_or_default())
}

fn es_cero(cuantos: &usize) -> bool {
    *cuantos == 0
}

/// En una lista se salta solo lo que no se entiende: por una IA que no se conoce no se van los demás hilos.
pub(crate) fn los_conocidos<'de, D: Deserializer<'de>, T: DeserializeOwned>(lee: D) -> Result<Vec<T>, D::Error> {
    Ok(conocidos(Vec::deserialize(lee)?))
}

fn columna_a_columna<'de, D: Deserializer<'de>, T: DeserializeOwned>(lee: D) -> Result<Vec<Vec<T>>, D::Error> {
    Ok(Vec::deserialize(lee)?.into_iter().map(conocidos).collect())
}

fn conocidos<T: DeserializeOwned>(lista: Vec<Value>) -> Vec<T> {
    lista.into_iter().filter_map(|uno| serde_json::from_value(uno).ok()).collect()
}

pub fn sitio() -> PathBuf {
    std::env::var_os("KIRI_DATOS")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(|base| PathBuf::from(base).join("kiri")))
        .unwrap_or_else(|| PathBuf::from("kiri-datos"))
}

/// Con esto cogido se sabe que está abierto.
pub const ABIERTO: &str = "abierto";

/// Donde se apunta la memoria mientras kiri está abierto, y lo que haya que contarle a la persona.
pub struct Cuaderno {
    sitio: PathBuf,
    aviso: Option<String>,
    /// Ya sabe que no se está guardando: se le dice una vez, no en cada intento.
    avisado: bool,
}

impl Cuaderno {
    pub fn abre(sitio: PathBuf) -> (Self, Memoria) {
        let (memoria, aviso, avisado) = match lee_json(&ruta_memoria(&sitio)) {
            Lectura::Bien(memoria) => (memoria, None, false),
            Lectura::NoHay => (Memoria::default(), None, false),
            Lectura::Rota(apartada) => {
                let aviso = t!("memory.broken", path = apartada.display()).into_owned();
                (Memoria::default(), Some(aviso), false)
            }
            Lectura::Cogida(error) => {
                let aviso = t!("memory.locked", error = error).into_owned();
                (Memoria::default(), Some(aviso), true)
            }
        };
        let letra = memoria.letra.clamp(12., 20.);
        let mut memoria = Memoria { letra, ..memoria };
        open_in_atlantic(&mut memoria);
        undo_copies_from_here(&mut memoria, &sitio);
        (Self { sitio, aviso, avisado }, memoria)
    }

    pub fn guarda(&mut self, memoria: &Memoria) {
        match escribe_json(&ruta_memoria(&self.sitio), memoria) {
            Ok(()) => self.avisado = false,
            Err(error) if !self.avisado => {
                self.avisado = true;
                self.aviso = Some(t!("memory.not_saved", error = error).into_owned());
            }
            Err(_) => {}
        }
    }

    /// Lo que hay que contar, si hay algo nuevo.
    pub fn aviso(&mut self) -> Option<String> {
        self.aviso.take()
    }

    /// El número más alto de las charlas guardadas, aunque su hilo ya no esté en la lista: otro hilo
    /// con ese número escribiría encima.
    pub fn ultima_charla(&self) -> u64 {
        let Ok(archivos) = fs::read_dir(self.sitio.join("hilos")) else { return 0 };
        archivos
            .filter_map(|archivo| archivo.ok()?.file_name().to_str()?.split('.').next()?.parse().ok())
            .max()
            .unwrap_or(0)
    }
}

/// A data folder copied over from when the program was called Lup still names the copies for undoing where Lup had them.
/// Where kiri has that copy too, it is its own that it looks at: nothing of Lup's is read or changed.
fn undo_copies_from_here(memoria: &mut Memoria, sitio: &Path) {
    let lups = sitio.with_file_name("Lup");
    for vuelta in memoria.hilos.iter_mut().flat_map(|hilo| &mut hilo.vueltas) {
        let inside = vuelta.copia.as_ref().and_then(|copy| copy.strip_prefix(&lups).ok());
        if let Some(here) = inside.map(|inside| sitio.join(inside)).filter(|here| here.is_dir()) {
            vuelta.copia = Some(here);
        }
    }
}

fn ruta_memoria(sitio: &Path) -> PathBuf {
    sitio.join("memoria.json")
}

/// `memoria.json` as it was before an update, to go back to.
const BEFORE_UPDATE: &str = "memoria.before-update.json";

/// Whole and on the disk before it has its name.
fn writes_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let part = path.with_extension("copy-part");
    let mut file = insiste(5, || File::create(&part))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    insiste(5, || fs::rename(&part, path))
}

/// Copies the settings aside, over the copy from before. With none to copy, an old copy goes: it is from another time.
pub fn keeps_aside(site: &Path) -> io::Result<()> {
    let before = site.join(BEFORE_UPDATE);
    match insiste(5, || fs::read(ruta_memoria(site))) {
        Ok(bytes) => writes_whole(&before, &bytes),
        Err(error) if error.kind() == ErrorKind::NotFound => match fs::remove_file(before) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },
        Err(error) => Err(error),
    }
}

/// Going back to the version before: if the settings are not as they were copied, the copy goes back, and what the new one
/// left is kept beside it.
pub fn takes_back(site: &Path, version: &str) -> io::Result<()> {
    let before = match insiste(5, || fs::read(site.join(BEFORE_UPDATE))) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        read => read?,
    };
    let settings = ruta_memoria(site);
    match insiste(5, || fs::read(&settings)) {
        Ok(now) if now == before => return Ok(()),
        Ok(now) => {
            let mut kept = site.join(format!("memoria.from-{version}.json"));
            // Never over one from another time.
            let mut other = 1;
            while kept.exists() {
                other += 1;
                kept = site.join(format!("memoria.from-{version}-{other}.json"));
            }
            writes_whole(&kept, &now)?;
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    writes_whole(&settings, &before)
}

pub fn ruta_charla(sitio: &Path, hilo: u64) -> PathBuf {
    sitio.join("hilos").join(format!("{hilo}.json"))
}

pub fn hay_charla(sitio: &Path, hilo: u64) -> bool {
    ruta_charla(sitio, hilo).is_file()
}

/// Las conversaciones que no guarda Claude Code las guarda kiri, para verlas al volver.
pub fn lee_charla(sitio: &Path, hilo: u64) -> Vec<Pieza> {
    match lee_json(&ruta_charla(sitio, hilo)) {
        Lectura::Bien(piezas) => conocidos(piezas),
        Lectura::NoHay => vec![],
        Lectura::Rota(apartada) => vec![Pieza::Aviso(t!("memory.chat_broken", path = apartada.display()).into_owned())],
        Lectura::Cogida(error) => vec![Pieza::Aviso(t!("memory.chat_locked", error = error).into_owned())],
    }
}

/// Lo mismo, solo para mirar: si está rota ni se aparta ni se avisa, que de eso se encarga quien la abre.
pub fn mira_charla(ruta: &Path) -> io::Result<Vec<Pieza>> {
    Ok(conocidos(serde_json::from_slice(&fs::read(ruta)?)?))
}

pub fn guarda_charla(sitio: &Path, hilo: u64, piezas: &[Pieza]) -> anyhow::Result<()> {
    escribe_json(&ruta_charla(sitio, hilo), &piezas)
}

/// Cómo ha ido al leer un archivo.
pub enum Lectura<T> {
    Bien(T),
    NoHay,
    /// No se entendía. Ahora está aquí, con otro nombre.
    Rota(PathBuf),
    /// Está, pero no se deja leer (o, si estaba roto, apartar).
    Cogida(io::Error),
}

/// Los archivos que están y no se han podido leer. Las charlas se leen y se guardan cada una por su
/// lado, así que se apuntan aquí para todos.
static INTOCABLES: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

pub fn lee_json<T: DeserializeOwned>(ruta: &Path) -> Lectura<T> {
    let lectura = match insiste(10, || fs::read(ruta)) {
        Ok(bruto) => match serde_json::from_slice(&bruto) {
            Ok(valor) => Lectura::Bien(valor),
            Err(_) => aparta(ruta).map_or_else(Lectura::Cogida, Lectura::Rota),
        },
        Err(error) if error.kind() == ErrorKind::NotFound => Lectura::NoHay,
        Err(error) => Lectura::Cogida(error),
    };
    let mut intocables = INTOCABLES.lock().unwrap();
    if matches!(lectura, Lectura::Cogida(_)) {
        intocables.insert(ruta.to_path_buf());
    } else {
        intocables.remove(ruta);
    }
    lectura
}

/// Le cambia el nombre a lo que no se entiende, por si hay que rescatarlo. Uno que nadie tenga:
/// cambiar el nombre a un archivo borra al que ya se llame así.
fn aparta(ruta: &Path) -> io::Result<PathBuf> {
    let cuando = sistema::fecha_y_hora();
    let mut apartado = ruta.with_extension(format!("roto-{cuando}.json"));
    let mut otro = 2;
    while apartado.exists() {
        apartado = ruta.with_extension(format!("roto-{cuando}-{otro}.json"));
        otro += 1;
    }
    insiste(5, || fs::rename(ruta, &apartado))?;
    Ok(apartado)
}

/// Un antivirus o una copia de seguridad cogen un archivo un momento y lo sueltan: se espera un poco
/// y se vuelve a probar.
pub fn insiste<T>(veces: usize, mut prueba: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 1..veces {
        match prueba() {
            Err(error) if error.kind() != ErrorKind::NotFound => std::thread::sleep(Duration::from_millis(50)),
            fin => return fin,
        }
    }
    prueba()
}

/// Primero entero en un archivo aparte, y en el disco de verdad, y luego se cambia uno por otro: si se
/// va la luz a medias, queda el de antes.
pub fn escribe_json(ruta: &Path, valor: &impl Serialize) -> anyhow::Result<()> {
    // De uno en uno: dos a la vez usarían el mismo archivo aparte.
    static TURNO: Mutex<()> = Mutex::new(());
    let _turno = TURNO.lock().unwrap();
    if INTOCABLES.lock().unwrap().contains(ruta) {
        anyhow::bail!("{}", t!("memory.not_overwritten", path = ruta.display()));
    }
    if let Some(carpeta) = ruta.parent() {
        fs::create_dir_all(carpeta)?;
    }
    let nuevo = ruta.with_extension("nuevo");
    let mut archivo = insiste(5, || File::create(&nuevo))?;
    archivo.write_all(&serde_json::to_vec_pretty(valor)?)?;
    archivo.sync_all()?;
    drop(archivo);
    insiste(5, || fs::rename(&nuevo, ruta))?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use std::os::windows::fs::OpenOptionsExt as _;

    use serde_json::json;

    use super::*;

    fn carpeta(nombre: &str) -> PathBuf {
        std::env::temp_dir().join(format!("kiri-{nombre}-{}", std::process::id()))
    }

    /// Una carpeta de usar y tirar con esto en `memoria.json`.
    fn con_memoria(nombre: &str, texto: &str) -> PathBuf {
        let sitio = carpeta(nombre);
        fs::create_dir_all(&sitio).unwrap();
        fs::write(sitio.join("memoria.json"), texto).unwrap();
        sitio
    }

    #[test]
    fn going_back_from_an_update_keeps_both_the_old_settings_and_the_new_ones() {
        let site = con_memoria("before-update", "old");
        let read = |name: &str| fs::read_to_string(site.join(name)).unwrap();
        keeps_aside(&site).unwrap();
        takes_back(&site, "0.6.0").unwrap();
        assert!(!site.join("memoria.from-0.6.0.json").exists(), "nothing changed, nothing to keep");
        for (new, kept) in [("new", "memoria.from-0.6.0.json"), ("newer", "memoria.from-0.6.0-2.json")] {
            fs::write(site.join("memoria.json"), new).unwrap();
            takes_back(&site, "0.6.0").unwrap();
            assert_eq!((read("memoria.json").as_str(), read(kept).as_str()), ("old", new));
        }
        assert_eq!(read("memoria.from-0.6.0.json"), "new", "written over");
        fs::remove_dir_all(site).ok();
    }

    /// Lo deja cogido, como un antivirus: mientras viva lo que devuelve, nadie más puede tocarlo.
    fn coge(ruta: PathBuf) -> File {
        File::options().read(true).share_mode(0).open(ruta).unwrap()
    }

    fn apartados(sitio: &Path) -> Vec<PathBuf> {
        let todos = fs::read_dir(sitio).unwrap().map(|archivo| archivo.unwrap().path());
        todos.filter(|ruta| ruta.to_string_lossy().contains(".roto")).collect()
    }

    #[test]
    fn default_config_keeps_discord_off_and_refresh_ask_me() {
        let memory = Memoria::default();
        assert!(!memory.show_in_discord);
        assert_eq!(memory.refresh.mode, crate::handoff::when::Mode::AskMe);
    }

    #[test]
    fn unread_defaults_false_for_old_threads_and_persists_when_true() {
        let before = json!({"id": 9, "ia": "Claude", "proyecto": "C:\\proj", "titulo": "Old", "modo": "", "cuando": 0});
        let old: HiloGuardado = serde_json::from_value(before).unwrap();
        assert!(!old.unread);
        assert!(serde_json::to_value(&old).unwrap().get("unread").is_none());
        let mut marked = old;
        marked.unread = true;
        let saved = serde_json::to_string(&marked).unwrap();
        let reloaded: HiloGuardado = serde_json::from_str(&saved).unwrap();
        assert!(reloaded.unread);
    }

    #[test]
    fn discord_starts_off_and_a_yes_of_before_does_not_count() {
        assert!(!Memoria::default().show_in_discord);
        assert!(!Memoria::default().studio_gateway);
        assert!(!Memoria::default().decepticon_docker_host);
        // 0.4.0 saved `true` for everyone, without asking.
        let before: Memoria = serde_json::from_str(r#"{"discord": true}"#).unwrap();
        assert!(!before.show_in_discord);
        assert!(!before.decepticon_docker_host);
        let chosen: Memoria = serde_json::from_str(r#"{"show_in_discord": true, "decepticon_docker_host": true}"#).unwrap();
        assert!(chosen.show_in_discord);
        assert!(chosen.decepticon_docker_host);
        let json = serde_json::to_string(&chosen).unwrap();
        assert!(json.contains(r#""show_in_discord":true"#));
        assert!(json.contains(r#""decepticon_docker_host":true"#));
    }

    #[test]
    fn a_chat_from_before_folders_could_be_locked_opens_and_one_never_locked_is_saved_as_before() {
        let before = serde_json::json!({"id": 7, "ia": "Claude", "proyecto": "C:\\bakery", "titulo": "Menu", "modo": "", "cuando": 0});
        let chat: HiloGuardado = serde_json::from_value(before.clone()).unwrap();
        assert_eq!(chat.lock, None);
        assert!(serde_json::to_value(&chat).unwrap().get("lock").is_none());
        // What something else wrote there does not take the chat with it.
        let mut odd = before;
        odd["lock"] = serde_json::json!(7);
        assert_eq!(serde_json::from_value::<HiloGuardado>(odd).unwrap().lock, None);
    }

    #[test]
    fn vuelve_igual_que_se_guardo() {
        let sitio = carpeta("memoria");
        let mut memoria = Memoria::default();
        memoria.hilos.push(HiloGuardado {
            id: 7, ia: Ia::Codex, proyecto: "C:\\ñu".into(), sesion: Some("s".into()),
            titulo: "Arreglar".into(), titulo_a_mano: false, mensajes: 4, titulado: Some(3), modelo: None, esfuerzo: Some("high".into()),
            clave_de: Some("openrouter".into()), modo: "plan".into(), cuando: 9, borrador: "Y también".into(),
            antes: vec![Tramo::entero("r")], lleno: Lleno::nuevo(76_000, 200_000, true),
            corte: Some(Corte { hasta: Some("m1".into()), ..Corte::default() }), vueltas: vec![],
            mudado: Some("Ahora estás en otra carpeta.".into()), handoff: History::default(), shown_from: None, crew: None, crew_results: vec![], route: None,
            lock: Some("src/studio".into()),
            unread: true,
            account: Some("work".into()),
            limit_resume: Some(9_000),
            limit_resume_sent: false,
        });
        memoria.finish = Some(Finish::Grain);
        memoria.avisa_al = Tope(None);
        memoria.ayuda = Ayuda { pasos: true, encargo: Some("En verso".into()), veces: 3, ..Ayuda::default() };
        memoria.borrador = "Una carta\nnueva".into();
        memoria.sin_copias = true;
        memoria.con_claves = vec!["C:\\ñu".into()];
        memoria.gustos = vec![Gusto { ia: Ia::Claude, modelo: Some("haiku".into()), esfuerzo: Some("low".into()), clave_de: None }];
        memoria.proveedores = vec![Proveedor::del_catalogo("openrouter", "OpenRouter", None, None, None)];
        memoria.mesa = vec![vec![HuecoGuardado::Hilo(7), HuecoGuardado::Cambios("C:\\ñu".into()), HuecoGuardado::Studio("C:\\ñu".into())]];
        let (uno, otro) = (PathBuf::from("C:\\ñu\\a.md"), PathBuf::from("C:\\ñu\\b.md"));
        memoria.mesa.push(vec![HuecoGuardado::Archivo(otro.clone())]);
        memoria.pestanas = vec![Juntos { se_ve: otro.clone(), todos: vec![uno, otro.clone()], de_paso: Some(otro) }];
        // La primera vez no hay nada que leer, y eso no es un fallo.
        let (mut cuaderno, vacia) = Cuaderno::abre(sitio.clone());
        assert_eq!((vacia, cuaderno.aviso()), (Memoria::default(), None));
        cuaderno.guarda(&memoria);
        cuaderno.guarda(&memoria);
        assert_eq!(cuaderno.aviso(), None);
        assert_eq!(Cuaderno::abre(sitio.clone()).1, memoria);
        fs::remove_dir_all(sitio).ok();
    }

    #[test]
    fn an_undo_copy_brought_over_from_lup_is_looked_for_in_kiris_own_folder() {
        let base = carpeta("brought-over");
        let (lups, ours) = (base.join("Lup"), base.join("kiri"));
        fs::create_dir_all(ours.join("vueltas").join("7-100")).unwrap();
        let undo = |copy: &Path| {
            json!({"mensaje": "m", "hablado": false, "archivos": 1, "copia": copy, "sesion": null, "corte": null,
                "antes": [], "mudado": null})
        };
        let here_too = lups.join("vueltas").join("7-100");
        let only_lups = lups.join("vueltas").join("7-200");
        let elsewhere = base.join("other").join("vueltas").join("7-100");
        let chat = json!({"id": 7, "ia": "Claude", "proyecto": "C:\\a", "titulo": "", "modo": "", "cuando": 0,
            "vueltas": [undo(&here_too), undo(&only_lups), undo(&elsewhere)]});
        fs::write(ours.join("memoria.json"), json!({"hilos": [chat]}).to_string()).unwrap();
        let (_, memory) = Cuaderno::abre(ours.clone());
        let copies: Vec<PathBuf> = memory.hilos[0].vueltas.iter().filter_map(|one| one.copia.clone()).collect();
        assert_eq!(copies, [ours.join("vueltas").join("7-100"), only_lups, elsewhere]);
        fs::remove_dir_all(base).ok();
    }

    #[test]
    fn las_pestanas_se_entienden_con_uno_de_antes() {
        // El de antes solo conoce la mesa, con un archivo en cada hueco, y no apunta nada de pestañas.
        let de_antes: Memoria = serde_json::from_value(json!({"mesa": [[{"Archivo": "C:\\a.md"}]]})).unwrap();
        assert_eq!((de_antes.mesa.len(), de_antes.pestanas.len()), (1, 0));
        // Y lo que se apunta ahora, él lo lee: en la mesa no hay nada que no conozca.
        let juntos = Juntos { se_ve: "C:\\a.md".into(), todos: vec!["C:\\a.md".into(), "C:\\b.md".into()], de_paso: None };
        let ahora = serde_json::to_value(Memoria { pestanas: vec![juntos], ..de_antes }).unwrap();
        assert_eq!(ahora["mesa"], json!([[{"Archivo": "C:\\a.md"}]]));
        assert_eq!(ahora["pestanas"][0]["todos"].as_array().unwrap().len(), 2);
        // Unas que no se entienden no se llevan lo demás por delante.
        let raras = json!({"letra": 17., "pestanas": [7, {"todos": []}, {"se_ve": "C:\\a.md", "todos": ["C:\\a.md"]}]});
        let raras: Memoria = serde_json::from_value(raras).unwrap();
        assert_eq!((raras.letra, raras.pestanas.len()), (17., 1));
    }

    #[test]
    fn the_number_of_a_thread_that_is_gone_is_not_given_again() {
        // One saved by a kiri that did not write the highest down.
        let threads = json!([{"id": 4, "ia": "Claude", "proyecto": "C:\\a", "titulo": "", "modo": "", "cuando": 9},
            {"id": 5, "ia": "Claude", "proyecto": "C:\\a", "titulo": "", "modo": "", "cuando": 9}]);
        let mut memory: Memoria = serde_json::from_value(json!({"hilos": threads})).unwrap();
        assert_eq!((memory.next_thread(0), memory.next_thread(8)), (6, 9));
        memory.forget_thread(5);
        assert_eq!((memory.hilos.len(), memory.next_thread(0)), (1, 6));
        memory.forget_thread(4);
        let again: Memoria = serde_json::from_value(serde_json::to_value(&memory).unwrap()).unwrap();
        assert_eq!(again.next_thread(0), 6);
    }

    #[test]
    fn de_un_hilo_sin_nada_a_medio_escribir_no_se_apunta_nada_de_mas() {
        let suelto = json!({
            "id": 7, "ia": "Codex", "proyecto": "C:\\a", "sesion": null, "titulo": "", "titulo_a_mano": false,
            "modelo": null, "esfuerzo": null, "modo": "plan", "cuando": 9,
        });
        let hilo: HiloGuardado = serde_json::from_value(suelto.clone()).unwrap();
        assert_eq!((hilo.borrador.as_str(), hilo.lleno), ("", None));
        assert_eq!(serde_json::to_value(hilo).unwrap(), suelto);
        // Una medida que no se entiende no se lleva el hilo por delante.
        let mut raro = suelto;
        raro["lleno"] = json!({"lleva": 7, "cabe": 0, "se_resume": true});
        assert_eq!(serde_json::from_value::<HiloGuardado>(raro).unwrap().lleno, None);
    }

    #[test]
    fn un_archivo_roto_se_aparta_y_se_empieza_de_cero() {
        let sitio = con_memoria("rota", "{a medias");
        let (mut cuaderno, memoria) = Cuaderno::abre(sitio.clone());
        assert_eq!(memoria, Memoria::default());
        let apartado = apartados(&sitio).pop().expect("se aparta");
        assert_eq!(fs::read_to_string(&apartado).unwrap(), "{a medias");
        let aviso = cuaderno.aviso().expect("se avisa");
        assert!(aviso.contains(&apartado.display().to_string()), "{aviso}");
        assert_eq!(cuaderno.aviso(), None, "una sola vez");
        // De cero, pero se vuelve a guardar.
        cuaderno.guarda(&memoria);
        assert!(sitio.join("memoria.json").exists());
        fs::remove_dir_all(sitio).ok();
    }

    #[test]
    fn apartar_no_pisa_lo_que_ya_estaba_apartado() {
        let sitio = carpeta("rotas");
        for texto in ["{uno", "{dos", "{tres"] {
            con_memoria("rotas", texto);
            Cuaderno::abre(sitio.clone());
        }
        let mut quedan: Vec<_> = apartados(&sitio).into_iter().map(|ruta| fs::read_to_string(ruta).unwrap()).collect();
        quedan.sort();
        assert_eq!(quedan, ["{dos", "{tres", "{uno"]);
        fs::remove_dir_all(sitio).ok();
    }

    #[test]
    fn lo_que_no_se_deja_leer_no_se_pisa() {
        let sitio = con_memoria("cogida", r#"{"letra":18}"#);
        let archivo = sitio.join("memoria.json");
        let cogido = coge(archivo.clone());
        let (mut cuaderno, memoria) = Cuaderno::abre(sitio.clone());
        assert_eq!(memoria, Memoria::default());
        assert!(cuaderno.aviso().is_some());
        // Aunque luego se deje: lo que hay ahí no lo ha visto esta sesión. Y ya se ha dicho.
        drop(cogido);
        cuaderno.guarda(&memoria);
        assert_eq!(cuaderno.aviso(), None);
        assert_eq!(fs::read_to_string(archivo).unwrap(), r#"{"letra":18}"#);
        let (mut cuaderno, memoria) = Cuaderno::abre(sitio.clone());
        assert_eq!((memoria.letra, cuaderno.aviso()), (18., None), "la próxima vez vuelve todo");
        cuaderno.guarda(&Memoria::default());
        assert_eq!(Cuaderno::abre(sitio.clone()).1.letra, 15., "y se vuelve a guardar");
        fs::remove_dir_all(sitio).ok();
    }

    #[test]
    fn si_lo_sueltan_enseguida_ni_se_nota() {
        let sitio = con_memoria("soltada", r#"{"letra":18}"#);
        let cogida_un_momento = || {
            let cogido = coge(sitio.join("memoria.json"));
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(60));
                drop(cogido);
            })
        };
        let suelta = cogida_un_momento();
        let (mut cuaderno, memoria) = Cuaderno::abre(sitio.clone());
        suelta.join().unwrap();
        assert_eq!((memoria.letra, cuaderno.aviso()), (18., None));
        let suelta = cogida_un_momento();
        cuaderno.guarda(&Memoria { letra: 13., ..memoria });
        suelta.join().unwrap();
        assert_eq!(cuaderno.aviso(), None);
        assert_eq!(Cuaderno::abre(sitio.clone()).1.letra, 13.);
        fs::remove_dir_all(sitio).ok();
    }

    #[test]
    fn se_insiste_unas_pocas_veces_y_nunca_con_lo_que_no_existe() {
        let prueba = |errores: &[ErrorKind]| {
            let mut van = 0;
            let fin = insiste(3, || {
                van += 1;
                errores.get(van - 1).map_or(Ok(()), |clase| Err((*clase).into()))
            });
            (fin.is_ok(), van)
        };
        assert_eq!(prueba(&[ErrorKind::PermissionDenied; 2]), (true, 3));
        assert_eq!(prueba(&[ErrorKind::PermissionDenied; 9]), (false, 3));
        assert_eq!(prueba(&[ErrorKind::NotFound; 9]), (false, 1));
    }

    #[test]
    fn the_focus_view_is_kept_and_a_memory_from_a_kiri_without_it_has_it_off() {
        let sitio = con_memoria("focus", r#"{"lateral":false}"#);
        let (mut book, old) = Cuaderno::abre(sitio.clone());
        assert_eq!((old.focus_view, old.lateral), (false, false));
        book.guarda(&Memoria { focus_view: true, ..old });
        assert!(Cuaderno::abre(sitio.clone()).1.focus_view);
        fs::remove_dir_all(sitio).ok();
    }

    #[test]
    fn una_memoria_de_una_version_vieja_se_entiende() {
        let sitio = con_memoria("vieja", r#"{"tema":"Blanco","letra":99}"#);
        let (_, memoria) = Cuaderno::abre(sitio.clone());
        assert_eq!((memoria.tema, memoria.letra, memoria.modo.as_str()), (Tema::Blanco, 20., "default"));
        fs::remove_dir_all(sitio).ok();
    }

    #[test]
    fn a_black_nobody_chose_opens_in_atlantic_once_and_a_chosen_one_stays() {
        for (saved, theme) in [
            (r#"{"tema":"Negro"}"#, Tema::Atlantic),
            (r#"{"tema":"Blanco"}"#, Tema::Blanco),
            (r#"{"tema":"Sistema"}"#, Tema::Sistema),
            (r#"{"tema":"Negro","finish":"Clean"}"#, Tema::Negro),
            // A finish of a later kiri: the theme was still chosen.
            (r#"{"tema":"Negro","finish":"Marble"}"#, Tema::Negro),
        ] {
            let sitio = con_memoria("atlantic", saved);
            let (mut book, memory) = Cuaderno::abre(sitio.clone());
            assert_eq!(memory.tema, theme, "{saved}");
            // Tetsu chosen now stays Tetsu.
            book.guarda(&Memoria { tema: Tema::Negro, ..memory });
            assert_eq!(Cuaderno::abre(sitio.clone()).1.tema, Tema::Negro, "{saved}");
            fs::remove_dir_all(sitio).ok();
        }
    }

    #[test]
    fn closing_goes_to_the_tray_unless_the_person_has_said_otherwise() {
        for (saved, on_close, told) in [
            ("{}", OnClose::Tray, false),
            (r#"{"on_close":"Ask","told_of_tray":true}"#, OnClose::Ask, true),
            // Written by a later kiri with something else to choose.
            (r#"{"on_close":"Sleep"}"#, OnClose::Tray, false),
        ] {
            let memoria: Memoria = serde_json::from_str(saved).unwrap();
            assert_eq!((memoria.on_close, memoria.told_of_tray), (on_close, told), "{saved}");
            // And what is written is read back.
            let again: Memoria = serde_json::from_str(&serde_json::to_string(&memoria).unwrap()).unwrap();
            assert_eq!(again, memoria);
        }
    }

    #[test]
    fn a_memory_from_before_updates_says_to_tell_and_what_is_chosen_is_kept() {
        use updates::Mode;
        for (saved, mode) in [
            ("{}", Mode::Tell),
            (r#"{"updates":{}}"#, Mode::Tell),
            (r#"{"updates":{"mode":"Itself"}}"#, Mode::Itself),
            (r#"{"updates":{"mode":"Never","found":"odd"}}"#, Mode::Never),
            // A later kiri with something else to choose, or something else altogether.
            (r#"{"updates":{"mode":"Weekly","looked":5}}"#, Mode::Tell),
            (r#"{"updates":"odd"}"#, Mode::Tell),
        ] {
            let memoria: Memoria = serde_json::from_str(saved).unwrap();
            assert_eq!(memoria.updates.mode, mode, "{saved}");
            let again: Memoria = serde_json::from_str(&serde_json::to_string(&memoria).unwrap()).unwrap();
            assert_eq!(again, memoria);
        }
    }

    #[test]
    fn de_la_ia_en_la_que_no_se_ha_elegido_nada_vale_lo_suyo() {
        let gustos = [Gusto { modelo: Some("gpt-6".into()), ..Gusto::de_serie(Ia::Codex) }];
        assert_eq!(Gusto::de(Ia::Codex, &gustos), gustos[0]);
        assert_eq!(Gusto::de(Ia::Claude, &gustos), Gusto { ia: Ia::Claude, modelo: None, esfuerzo: None, clave_de: None });
    }

    #[test]
    fn lo_que_no_se_conoce_se_salta_y_lo_demas_queda() {
        let hilo = |id: u64, ia: &str| {
            format!(
                r#"{{"id":{id},"ia":"{ia}","proyecto":"C:\\ñu","sesion":null,"titulo":"","modelo":null,"modo":"","cuando":1}}"#
            )
        };
        let texto = format!(
            r#"{{"tema":"Alba","letra":17,"proyectos":["C:\\ñu",7],"hilos":[{},{},{}],"preferidas":["Nueva","Codex"],
                "gustos":[{{"ia":"Nueva"}},{{"ia":"Codex","modelo":"gpt-6"}}],
                "mesa":[[{{"Hilo":2}},{{"Video":"x"}}],[{{"Video":"y"}},{{"Archivo":"C:\\ñu\\a"}}]],"ventana":"rara"}}"#,
            hilo(1, "Nueva"), hilo(2, "Codex"), r#"{"id":3}"#,
        );
        let sitio = con_memoria("futura", &texto);
        let (mut cuaderno, memoria) = Cuaderno::abre(sitio.clone());
        assert_eq!((cuaderno.aviso(), apartados(&sitio)), (None, vec![]));
        assert_eq!((memoria.tema, memoria.letra, memoria.ventana), (Tema::Atlantic, 17., None));
        assert_eq!(memoria.hilos.iter().map(|hilo| hilo.id).collect::<Vec<_>>(), [2]);
        assert_eq!((memoria.proyectos, memoria.preferidas), (vec!["C:\\ñu".into()], vec![Ia::Codex]));
        assert_eq!(memoria.gustos, [Gusto { modelo: Some("gpt-6".into()), ..Gusto::de_serie(Ia::Codex) }]);
        assert_eq!(memoria.mesa, [[HuecoGuardado::Hilo(2)], [HuecoGuardado::Archivo("C:\\ñu\\a".into())]]);
        fs::remove_dir_all(sitio).ok();
    }

    #[test]
    fn what_an_older_kiri_saved_about_its_workflows_is_passed_over() {
        let old = r#"{"letra":17,"flows":[{"project":"C:\\one","task":"Web","way":"Everything","changed":[]}]}"#;
        let memory: Memoria = serde_json::from_str(old).unwrap();
        assert_eq!(memory, Memoria { letra: 17., finish: None, ..Memoria::default() });
    }

    #[test]
    fn si_no_se_puede_guardar_se_dice_una_vez() {
        let sitio = con_memoria("llena", "{}");
        let (mut cuaderno, memoria) = Cuaderno::abre(sitio.clone());
        for _ in 0..2 {
            let cogido = coge(sitio.join("memoria.json"));
            cuaderno.guarda(&memoria);
            assert!(cuaderno.aviso().is_some());
            cuaderno.guarda(&memoria);
            assert_eq!(cuaderno.aviso(), None);
            // Si se arregla y vuelve a fallar, es otra vez.
            drop(cogido);
            cuaderno.guarda(&memoria);
            assert_eq!(cuaderno.aviso(), None);
        }
        fs::remove_dir_all(sitio).ok();
    }

    #[test]
    fn una_charla_rota_se_aparta_y_lo_dice_ella_misma() {
        let sitio = carpeta("charla-rota");
        guarda_charla(&sitio, 3, &[]).unwrap();
        fs::write(sitio.join("hilos/3.json"), "[a medias").unwrap();
        let piezas = lee_charla(&sitio, 3);
        let apartada = apartados(&sitio.join("hilos")).pop().expect("se aparta");
        assert!(matches!(&piezas[..], [Pieza::Aviso(aviso)] if aviso.contains(&apartada.display().to_string())));
        assert_eq!(fs::read_to_string(apartada).unwrap(), "[a medias");
        // Lo nuevo se guarda detrás del aviso.
        guarda_charla(&sitio, 3, &piezas).unwrap();
        assert_eq!(lee_charla(&sitio, 3), piezas);
        fs::remove_dir_all(sitio).ok();
    }

    #[test]
    fn una_charla_que_no_se_deja_leer_no_se_pisa() {
        let sitio = carpeta("charla-cogida");
        let piezas = [Pieza::Aviso("de antes".into())];
        guarda_charla(&sitio, 3, &piezas).unwrap();
        let cogida = coge(sitio.join("hilos/3.json"));
        let leida = lee_charla(&sitio, 3);
        drop(cogida);
        assert!(matches!(&leida[..], [Pieza::Aviso(aviso)] if aviso != "de antes"), "{leida:?}");
        assert!(guarda_charla(&sitio, 3, &leida).is_err());
        assert_eq!(lee_charla(&sitio, 3), piezas);
        // Ya se ha leído: se puede seguir.
        assert!(guarda_charla(&sitio, 3, &piezas).is_ok());
        fs::remove_dir_all(sitio).ok();
    }

    #[test]
    fn una_pieza_que_no_se_conoce_se_salta() {
        let sitio = carpeta("charla-futura");
        assert_eq!(lee_charla(&sitio, 3), [], "aún no hay nada");
        guarda_charla(&sitio, 3, &[]).unwrap();
        fs::write(sitio.join("hilos/3.json"), r#"[{"Aviso":"uno"},{"Cancion":7},{"Error":"dos"}]"#).unwrap();
        assert_eq!(lee_charla(&sitio, 3), [Pieza::Aviso("uno".into()), Pieza::Error("dos".into())]);
        fs::remove_dir_all(sitio).ok();
    }

    #[test]
    fn dos_que_guardan_a_la_vez_no_se_mezclan() {
        let sitio = carpeta("a-la-vez");
        std::thread::scope(|hilos| {
            for largo in [1, 5_000, 90_000, 400_000] {
                let sitio = &sitio;
                hilos.spawn(move || {
                    for _ in 0..15 {
                        guarda_charla(sitio, 3, &[Pieza::Aviso("ñ".repeat(largo))]).unwrap();
                    }
                });
            }
        });
        let piezas = lee_charla(&sitio, 3);
        assert!(matches!(&piezas[..], [Pieza::Aviso(aviso)] if aviso.chars().all(|letra| letra == 'ñ')));
        fs::remove_dir_all(sitio).ok();
    }

    #[test]
    fn se_sabe_el_numero_mas_alto_de_las_charlas_guardadas() {
        let sitio = carpeta("numeros");
        let (cuaderno, _) = Cuaderno::abre(sitio.clone());
        assert_eq!(cuaderno.ultima_charla(), 0);
        for id in [3, 12, 7] {
            guarda_charla(&sitio, id, &[]).unwrap();
        }
        fs::write(sitio.join("hilos/15.roto-2026-12-26-194512.json"), "").unwrap();
        fs::write(sitio.join("hilos/notas.txt"), "").unwrap();
        assert_eq!(cuaderno.ultima_charla(), 15);
        fs::remove_dir_all(sitio).ok();
    }
}
