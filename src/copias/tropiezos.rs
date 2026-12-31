//! Lo que se tuerce de verdad en un ordenador: archivos que no se dejan leer, rutas larguísimas, cortes a mitad y
//! una IA que toca git por su cuenta. Nada de eso puede bloquear lo demás ni llevarse nada sin decirlo.

use std::fs;
use std::os::windows::fs::OpenOptionsExt as _;
use std::process::Command;

use super::llevar::Repaso;
use super::pruebas::*;
use super::quitar::quita_de;
use super::*;
use crate::repo::pruebas::{Carpeta, guarda_todo, pendiente, pon, repo_de_usar_y_tirar};

/// Un proyecto pequeño y una copia suya. El sitio va lo último: se borra cuando ya no hace falta.
fn sencilla(nombre: &str) -> (Carpeta, Carpeta, Copia) {
    let (base, sitio) = (repo_de_usar_y_tirar(nombre), otro_sitio(nombre));
    pon(&base, "pan.txt", "uno\ndos\ntres\n");
    pon(&base, "notas.txt", "mías\n");
    guarda_todo(&base, "primero");
    let copia = copias(&sitio, &base, &["Claude"]).remove(0);
    (base, sitio, copia)
}

/// La ruta tal cual para Windows: así se puede crear un «nul» de verdad, como hace Git Bash con «algo > nul».
fn tal_cual(ruta: &Path) -> PathBuf {
    PathBuf::from(format!(r"\\?\{}", ruta.display()))
}

/// Como lo tiene cogido Word: nadie más puede ni leerlo.
fn coge(ruta: &Path) -> fs::File {
    fs::File::options().read(true).write(true).share_mode(0).open(ruta).unwrap()
}

/// Una ruta de más de 259 letras dentro de esa carpeta.
fn larga() -> String {
    format!("{}/hondo.txt", vec!["x".repeat(60); 5].join("/"))
}

fn rutas(vista: &Comparada) -> Vec<&str> {
    vista.foto.tocados.iter().map(|tocado| tocado.ruta.as_str()).collect()
}

/// Un acceso a otra carpeta, como los hace una IA para no instalar todo otra vez. No pide permisos especiales.
fn enlaza(aqui: &Path, alli: &Path) {
    let hecho = Command::new("cmd").args(["/c", "mklink", "/J"]).args([aqui, alli]).output().unwrap();
    assert!(hecho.status.success() && aqui.is_dir(), "{hecho:?}");
}

fn porque(dicho: Result<Hecho, NoSePuede>) -> String {
    match dicho {
        Err(NoSePuede::Porque(porque)) => porque,
        otro => panic!("tenía que decir por qué no: {otro:?}"),
    }
}

fn pon_larga(base: &Path, texto: &str) {
    let ruta = dentro(base, &larga());
    fs::create_dir_all(ruta.parent().unwrap()).unwrap();
    fs::write(ruta, texto).unwrap();
}

// ---------------------------------------------------------------------------------------------
// Archivos que no se dejan leer

#[test]
fn un_archivo_que_no_se_lee_no_bloquea_nada() {
    let (base, sitio, mut copia) = sencilla("tropiezo-nul");
    pon(&copia.raiz, "pan.txt", "de la IA\n");
    fs::write(tal_cual(&copia.raiz).join("nul"), "error\n").unwrap();
    pon(&copia.raiz, "node_modules/algo.js", "1\n");
    fs::write(tal_cual(&copia.raiz).join("node_modules").join("nul"), "error\n").unwrap();
    let nombrados = ["node_modules/nul", "nul"];
    let vista = mira(&copia).unwrap();
    assert_eq!((vista.cuentas["pan.txt"], &vista.sin_leer[..]), ((1, 3), &nombrados.map(String::from)[..]));
    copia.llevada = lleva(&copia, None).unwrap().llevada;
    assert_eq!(copia.llevada.as_ref().unwrap().sin_leer, nombrados);
    assert_eq!((lee(&base, "pan.txt").as_str(), base.join("node_modules/algo.js").exists()), ("de la IA\n", true));
    devuelve(&copia).unwrap();
    assert_eq!(lee(&base, "pan.txt"), "uno\ndos\ntres\n");
    let visto = que_lleva(&copia).unwrap();
    assert_eq!(visto.sin_leer, nombrados);
    assert_eq!(quita_de(&sitio, &copia, &visto).unwrap(), None);
    assert!(!copia.raiz.exists());
    assert_eq!(git(&base, &["branch", "--format=%(refname:short)"]), "main");
}

#[test]
fn uno_cogido_en_la_carpeta_de_verdad_tampoco() {
    let (base, sitio, mut copia) = sencilla("tropiezo-cogido");
    pon(&copia.raiz, "pan.txt", "de la IA\n");
    pon(&base, "~$informe.docx", "Word\n");
    pon(&base, "notas.txt", "más mías\n");
    let _cogidos = [coge(&base.join("~$informe.docx")), coge(&base.join("notas.txt"))];
    let otra = copias(&sitio, &base, &["Pi"]).remove(0);
    assert_eq!(otra.sin_leer, ["~$informe.docx", "notas.txt"]);
    assert_eq!((lee(&otra.raiz, "notas.txt").as_str(), otra.raiz.join("~$informe.docx").exists()), ("mías\n", false));
    copia.llevada = lleva(&copia, None).unwrap().llevada;
    assert_eq!(lee(&base, "pan.txt"), "de la IA\n");
    devuelve(&copia).unwrap();
    assert_eq!(lee(&base, "pan.txt"), "uno\ndos\ntres\n");
}

/// Si hay que cambiar justo ese, no se puede saber qué hay dentro: se dice cuál es y no se toca nada.
#[test]
fn si_hay_que_cambiar_uno_cogido_se_dice_cual() {
    let (base, _sitio, copia) = sencilla("tropiezo-cogido-justo");
    pon(&copia.raiz, "pan.txt", "de la IA\n");
    pon(&copia.raiz, "notas.txt", "de la IA\n");
    pon(&base, "notas.txt", "más mías\n");
    let cogido = coge(&base.join("notas.txt"));
    assert!(porque(lleva(&copia, None)).contains("\"notas.txt\" can't be read"));
    drop(cogido);
    assert_eq!((lee(&base, "pan.txt"), lee(&base, "notas.txt")), ("uno\ndos\ntres\n".into(), "más mías\n".into()));
}

#[test]
fn uno_cogido_en_la_copia_no_impide_mirar_ni_llevar_lo_demas() {
    let (base, _sitio, copia) = sencilla("tropiezo-cogido-alli");
    pon(&copia.raiz, "pan.txt", "de la IA\n");
    pon(&copia.raiz, "notas.txt", "de la IA\n");
    pon(&copia.raiz, "datos.db", "una base de datos abierta\n");
    let _cogidos = [coge(&copia.raiz.join("datos.db")), coge(&copia.raiz.join("notas.txt"))];
    let vista = mira(&copia).unwrap();
    assert_eq!((rutas(&vista), vista.sin_leer.len()), (vec!["pan.txt"], 2));
    let visto = que_lleva(&copia).unwrap();
    assert_eq!((visto.sin_llevar, visto.sin_leer.len()), (1, 2));
    assert_eq!(lleva(&copia, None).unwrap().llevada.unwrap().sin_leer.len(), 2);
    assert_eq!((lee(&base, "pan.txt"), lee(&base, "notas.txt")), ("de la IA\n".into(), "mías\n".into()));
    assert!(!base.join("datos.db").exists());
}

// ---------------------------------------------------------------------------------------------
// Rutas larguísimas

#[test]
fn una_ruta_larguisima_se_ve_se_lleva_y_se_quita() {
    let (base, sitio, copia) = sencilla("tropiezo-larga");
    pon_larga(&copia.raiz, "hola\n");
    assert_eq!(rutas(&mira(&copia).unwrap()), [larga()]);
    assert_eq!(lleva(&copia, None).unwrap().llevada.unwrap().archivos, 1);
    assert_eq!(fs::read_to_string(dentro(&base, &larga())).unwrap(), "hola\n");
    assert_eq!(quita_de(&sitio, &copia, &que_lleva(&copia).unwrap()).unwrap(), None);
    assert!(!copia.raiz.exists());
}

// ---------------------------------------------------------------------------------------------
// Cortes a mitad

/// Git borra casi todo, se atraganta con lo último y olvida la copia. La lista sigue sabiendo que es suya.
#[test]
fn lo_que_se_queda_a_medio_quitar_se_puede_acabar() {
    let (base, sitio, copia) = sencilla("tropiezo-a-medias");
    pon(&copia.raiz, "pan.txt", "de la IA\n");
    guarda_todo(&copia.raiz, "La IA lo guarda");
    let punta = git(&copia.raiz, &["rev-parse", "HEAD"]);
    fs::write(tal_cual(&copia.raiz).join("nul"), "error\n").unwrap();
    pon(&base, ".git/kiri/claude-1/quitando.json", &format!(r#"{{"punta":"{punta}"}}"#));
    let quita = ["worktree", "remove", "--force", &copia.raiz.to_string_lossy()];
    assert!(Git::en(&base).bruto(&quita, b"").is_err() && copia.raiz.exists());
    // Y otra vez que se probó y se cortó enseguida.
    fs::create_dir(copia.raiz.with_extension("resto")).unwrap();
    let visto = que_lleva(&copia).unwrap();
    assert!(visto.ya_no_esta() && visto.a_medio_quitar);
    assert_eq!(quita_de(&sitio, &copia, &visto).unwrap(), None);
    assert!(!copia.raiz.exists() && !base.join(".git/kiri/claude-1").exists());
    assert_eq!(git(&base, &["branch", "--format=%(refname:short)"]), "main");
    assert_eq!(git(&base, &["worktree", "list"]).lines().count(), 1);
}

/// Se probó a quitarla y no se pudo, y la IA siguió trabajando en ella: lo que se apuntó entonces ya no vale.
#[test]
fn lo_apuntado_de_otra_vez_no_vale_si_la_copia_sigue_entera() {
    let (base, sitio, copia) = sencilla("tropiezo-otra-vez");
    pon(&base, ".git/kiri/claude-1/quitando.json", &format!(r#"{{"punta":"{}"}}"#, copia.base));
    pon(&copia.raiz, "pan.txt", "de la IA\n");
    guarda_todo(&copia.raiz, "La IA lo guarda");
    let visto = que_lleva(&copia).unwrap();
    let abierto = fs::File::open(copia.raiz.join("pan.txt")).unwrap();
    assert!(quita_de(&sitio, &copia, &visto).unwrap_err().to_string().contains("Something has that copy open"));
    assert_eq!(lee(&copia.raiz, "notas.txt"), "mías\n");
    drop(abierto);
    assert_eq!(quita_de(&sitio, &copia, &visto).unwrap(), None);
    assert_eq!(git(&base, &["branch", "--format=%(refname:short)"]), "main");
}

/// Si kiri se cierra con los cambios ya en su sitio, al volver se sabe qué se hizo y se puede deshacer.
#[test]
fn lo_que_no_dio_tiempo_a_apuntar_se_recuerda() {
    let (base, sitio) = (repo_de_usar_y_tirar("tropiezo-sin-apuntar"), otro_sitio("tropiezo-sin-apuntar"));
    pon(&base, "pan.txt", "uno\r\ndos\r\ntres\r\n");
    guarda_todo(&base, "primero");
    let mut copia = copias(&sitio, &base, &["Claude"]).remove(0);
    pon(&copia.raiz, "pan.txt", "de la IA\n");
    let hecho = lleva(&copia, None).unwrap();
    // Lo último que se hace es poner en su sitio lo apartado: tampoco dio tiempo.
    let suyo = base.join(".git/kiri/claude-1");
    let apartado = suyo.join(format!("antes-{}", &hecho.llevada.as_ref().unwrap().habia[..12]));
    fs::create_dir_all(suyo.join("en-marcha")).unwrap();
    fs::rename(&apartado, suyo.join("en-marcha/apartado")).unwrap();
    assert_eq!(recupera(&base).unwrap(), Repaso { a_un_lado: vec![], sin_apuntar: vec![hecho.clone()] });
    assert!(apartado.exists() && !suyo.join("en-marcha").exists());
    ya_apuntado(&base, &hecho).unwrap();
    assert_eq!(recupera(&base).unwrap(), Repaso::default());
    copia.llevada = hecho.llevada;
    let deshecho = devuelve(&copia).unwrap();
    assert_eq!(lee(&base, "pan.txt"), "uno\r\ndos\r\ntres\r\n");
    assert_eq!((recupera(&base).unwrap().sin_apuntar, deshecho.llevada.is_none()), (vec![deshecho.clone()], true));
}

/// Lo que se haya hecho en la carpeta después de llevarlos no se va con ellos: hay que decir qué es.
#[test]
fn al_sacarlos_se_sabe_lo_que_se_queda() {
    let (base, sitio) = (repo_de_usar_y_tirar("tropiezo-despues"), otro_sitio("tropiezo-despues"));
    pon(&base, "pan.txt", "uno\n");
    guarda_todo(&base, "primero");
    let mut dos = copias(&sitio, &base, &["Claude", "Pi"]);
    pon(&dos[0].raiz, "pan.txt", "de Claude\n");
    pon(&dos[1].raiz, "pan.txt", "de Pi\n");
    let hecho = lleva(&dos[0], None).unwrap();
    assert_eq!(hecho.se_queda, [""; 0]);
    dos[0].llevada = hecho.llevada;
    // El hilo sigue trabajando en la carpeta de verdad.
    pon(&base, "horno.txt", "de Claude, después\n");
    let hecho = lleva(&dos[1], Some(&dos[0])).unwrap();
    assert_eq!((hecho.en_vez_de.as_deref(), &hecho.se_queda[..]), (Some("claude-1"), &["horno.txt".to_string()][..]));
    dos[1].llevada = hecho.llevada;
    pon(&base, "vitrina.txt", "de Pi, después\n");
    assert_eq!(devuelve(&dos[1]).unwrap().se_queda, ["vitrina.txt"]);
    assert_eq!((lee(&base, "pan.txt").as_str(), base.join("horno.txt").exists()), ("uno\n", true));
}

/// Lo que la persona hizo con la carpeta a medias solo está ahí: no se va con la copia.
#[test]
fn quitar_la_copia_no_se_lleva_lo_rescatado() {
    let (base, sitio, copia) = sencilla("tropiezo-rescatado");
    pon(&copia.raiz, "pan.txt", "de la IA\n");
    let en_marcha = base.join(".git/kiri/claude-1/en-marcha");
    pon(&en_marcha, "apartado/pan.txt", "uno\ndos\ntres\n");
    fs::create_dir_all(en_marcha.join("nuevo")).unwrap();
    pon(&en_marcha, "plan.json", r#"{"salen":["pan.txt"],"entran":["pan.txt"],"carpetas":[]}"#);
    pon(&base, "pan.txt", "de la IA, y tres horas mías encima\n");
    let aqui = recupera(&base).unwrap().a_un_lado.remove(0);
    let visto = que_lleva(&copia).unwrap();
    assert_eq!(visto.rescatado, [aqui.clone()]);
    quita_de(&sitio, &copia, &visto).unwrap();
    assert_eq!(lee(&aqui, "nuevo/pan.txt"), "de la IA, y tres horas mías encima\n");
}

// ---------------------------------------------------------------------------------------------
// De cuando se llamaba Lup

/// Una copia como las hacía entonces: su rama y lo que se apunta dentro de git llevan el nombre de antes.
fn de_antes(nombre: &str) -> (Carpeta, Carpeta, Copia) {
    let (base, sitio) = (repo_de_usar_y_tirar(nombre), otro_sitio(nombre));
    pon(&base, "pan.txt", "uno\n");
    guarda_todo(&base, "primero");
    let copia = prepara_en(&sitio, &base, &["Claude"], "Pon un pan nuevo", 1, false).unwrap().remove(0);
    let copia = Copia { rama: "lup/claude-1".into(), ..copia };
    haz(std::slice::from_ref(&copia), |_| {}).unwrap();
    (base, sitio, Copia { a_medias: false, ..copia })
}

/// Quien tuviera copias hechas las sigue llevando, deshaciendo y quitando, y no queda nada suelto de ellas.
#[test]
fn las_copias_de_cuando_se_llamaba_lup_siguen_valiendo() {
    let (base, sitio, mut copia) = de_antes("tropiezo-de-antes");
    assert_eq!(copia.nombre(), "claude-1");
    pon(&copia.raiz, "pan.txt", "de la IA\n");
    let hecho = lleva(&copia, None).unwrap();
    assert_eq!(lee(&base, "pan.txt"), "de la IA\n");
    assert_eq!(git(&base, &["for-each-ref", "--format=%(refname)", "refs/lup", "refs/kiri"]), "refs/lup/claude-1");
    // Lo que no dio tiempo a apuntar se encuentra igual, y se olvida en cuanto se apunta.
    assert_eq!(recupera(&base).unwrap().sin_apuntar, [hecho.clone()]);
    ya_apuntado(&base, &hecho).unwrap();
    assert_eq!(recupera(&base).unwrap(), Repaso::default());
    copia.llevada = hecho.llevada;
    devuelve(&copia).unwrap();
    assert_eq!(lee(&base, "pan.txt"), "uno\n");
    copia.llevada = None;
    assert_eq!(quita_de(&sitio, &copia, &que_lleva(&copia).unwrap()).unwrap(), None);
    assert!(!copia.raiz.exists() && !base.join(".git/lup/claude-1").exists());
    assert_eq!(git(&base, &["for-each-ref", "--format=%(refname:short)"]), "main");
}

/// En la lista van por su nombre corto: dos «claude-1» se confundirían.
#[test]
fn una_copia_nueva_no_se_llama_como_una_de_antes() {
    let (base, _sitio, _copia) = de_antes("tropiezo-dos-nombres");
    let nueva = copias(&otro_sitio("tropiezo-dos-nombres-ahora"), &base, &["Claude"]).remove(0);
    assert_eq!(nueva.rama, "kiri/claude-2");
}

/// Una se puede poner en vez de la otra, aunque sea de cada época.
#[test]
fn una_nueva_se_pone_en_vez_de_una_de_antes() {
    let (base, _sitio, mut vieja) = de_antes("tropiezo-en-vez");
    let sitio = otro_sitio("tropiezo-en-vez-ahora");
    let nueva = copias(&sitio, &base, &["Claude"]).remove(0);
    pon(&vieja.raiz, "pan.txt", "de la vieja\n");
    pon(&nueva.raiz, "pan.txt", "de la nueva\n");
    vieja.llevada = lleva(&vieja, None).unwrap().llevada;
    lleva(&nueva, Some(&vieja)).unwrap();
    assert_eq!(lee(&base, "pan.txt"), "de la nueva\n");
    // Lo último que se hizo con la vieja ya no vale: solo queda lo de la nueva.
    let sin_apuntar = recupera(&base).unwrap().sin_apuntar;
    assert_eq!(sin_apuntar.iter().map(|hecho| hecho.copia.as_str()).collect::<Vec<_>>(), ["claude-2"]);
}

#[test]
fn cada_copia_se_busca_donde_se_hizo() {
    let (ahora, antes) = (de_mentira("Claude", 1), Copia { rama: "lup/claude-1".into(), ..de_mentira("Claude", 1) });
    let base = Path::new(r"C:\local");
    assert_eq!(sitio_en(base, ahora.marca().unwrap()), Path::new(r"C:\local\kiri\copias"));
    assert_eq!(sitio_en(base, antes.marca().unwrap()), Path::new(r"C:\local\Lup\copias"));
    // Lo que no lleva ninguno de los dos nombres no es de kiri.
    assert_eq!(Copia { rama: "main".into(), ..ahora }.marca(), None);
}

// ---------------------------------------------------------------------------------------------
// Accesos a otras carpetas

/// Un proyecto y dos copias, cada una con dos accesos: a lo instalado en la carpeta de verdad y a una de fuera.
fn con_accesos(nombre: &str) -> (Carpeta, Carpeta, Carpeta, Vec<Copia>) {
    let (base, sitio) = (repo_de_usar_y_tirar(nombre), otro_sitio(nombre));
    let fuera = Carpeta::nueva(&format!("{nombre}-fuera"));
    pon(&base, ".gitignore", "node_modules/\n");
    pon(&base, "pan.txt", "uno\n");
    guarda_todo(&base, "primero");
    pon(&base, "node_modules/horno/index.js", "1\n");
    pon(&fuera, "fotos/pan.txt", "de fuera\n");
    let dos = copias(&sitio, &base, &["Claude", "Pi"]);
    for copia in &dos {
        enlaza(&copia.raiz.join("node_modules"), &base.join("node_modules"));
        fs::create_dir(copia.raiz.join("web")).unwrap();
        enlaza(&copia.raiz.join("web").join("acceso"), &fuera);
    }
    (base, sitio, fuera, dos)
}

/// Git no sabe quitar un acceso, y uno más viejo podría entrar en él y borrar lo de verdad.
#[test]
fn se_quita_con_accesos_dentro_y_no_se_toca_lo_de_fuera() {
    let (base, sitio, fuera, dos) = con_accesos("tropiezo-accesos");
    // La segunda ya se probó a quitar: git la ha olvidado y ha dejado los accesos.
    // Made so by hand, taking away git's own notes on it: a newer git, asked to remove it, follows the links.
    pon(&base, ".git/kiri/pi-1/quitando.json", &format!(r#"{{"punta":"{}"}}"#, dos[1].base));
    let pointer = fs::read_to_string(dos[1].raiz.join(".git")).unwrap();
    fs::remove_dir_all(pointer.trim().strip_prefix("gitdir: ").unwrap()).unwrap();
    fs::remove_file(dos[1].raiz.join(".git")).unwrap();
    fs::remove_file(dos[1].raiz.join("pan.txt")).unwrap();
    assert!(dos[1].raiz.join("node_modules").exists());
    for copia in &dos {
        assert_eq!(quita_de(&sitio, copia, &que_lleva(copia).unwrap()).unwrap(), None);
        assert!(!copia.raiz.exists());
        assert_eq!(lee(&base, "node_modules/horno/index.js"), "1\n");
        assert_eq!(lee(&fuera, "fotos/pan.txt"), "de fuera\n");
    }
    assert_eq!(git(&base, &["branch", "--format=%(refname:short)"]), "main");
}

/// Git 2.52 follows a junction and deletes what is behind it: undoing a half-made copy takes the links away first.
#[test]
fn undoing_a_half_made_copy_does_not_delete_what_is_behind_its_links() {
    let (base, _sitio, fuera, dos) = con_accesos("undo-links");
    // One at the top too, as a hook would leave it.
    enlaza(&dos[0].raiz.join("shortcut"), &fuera);
    deshaz(&dos[0]).unwrap();
    assert!(!dos[0].raiz.exists());
    assert_eq!(lee(&fuera, "fotos/pan.txt"), "de fuera\n");
    assert_eq!(lee(&base, "node_modules/horno/index.js"), "1\n");
}

#[test]
fn a_link_that_cannot_be_taken_away_keeps_git_from_being_called() {
    const BACKUP_SEMANTICS_AND_THE_LINK_ITSELF: u32 = 0x0220_0000;
    let (_base, _sitio, fuera, dos) = con_accesos("undo-links-stuck");
    // Held open without sharing its deletion, the link cannot be removed.
    let link = dos[0].raiz.join("web").join("acceso");
    let held = fs::File::options().read(true).share_mode(1).custom_flags(BACKUP_SEMANTICS_AND_THE_LINK_ITSELF).open(&link).unwrap();
    let why = format!("{:#}", deshaz(&dos[0]).unwrap_err());
    assert!(why.contains(&*rust_i18n::t!("remove.link_stuck")), "{why}");
    assert!(dos[0].raiz.join("pan.txt").exists(), "git was called");
    assert_eq!(lee(&fuera, "fotos/pan.txt"), "de fuera\n");
    drop(held);
    deshaz(&dos[0]).unwrap();
    assert_eq!(lee(&fuera, "fotos/pan.txt"), "de fuera\n");
}

/// Para git, lo que se ve por un acceso está en la copia. Se cuenta y se lleva como archivos normales, y se puede
/// deshacer; lo de fuera no se entera. Lo que git no sigue no se lleva, como siempre.
#[test]
fn lo_que_se_ve_por_un_acceso_se_lleva_como_archivos_normales() {
    let (base, _sitio, fuera, mut dos) = con_accesos("tropiezo-accesos-lleva");
    let copia = &mut dos[0];
    assert_eq!(rutas(&mira(copia).unwrap()), ["web/acceso/fotos/pan.txt"]);
    let visto = que_lleva(copia).unwrap();
    assert_eq!((visto.sin_llevar, &visto.fuera_de_git[..]), (1, &["node_modules".to_string()][..]));
    copia.llevada = lleva(copia, None).unwrap().llevada;
    assert_eq!(copia.llevada.as_ref().unwrap().sin, ["node_modules"]);
    assert!(!base.join("web/acceso").symlink_metadata().unwrap().is_symlink());
    assert_eq!(lee(&base, "web/acceso/fotos/pan.txt"), "de fuera\n");
    devuelve(copia).unwrap();
    assert!(!base.join("web").exists() && base.join("node_modules/horno/index.js").exists());
    assert_eq!(lee(&fuera, "fotos/pan.txt"), "de fuera\n");
}

// ---------------------------------------------------------------------------------------------
// Lo que hace la IA con git

/// Lo que hay en la carpeta de verdad es del disco, no de git: que ahora lo ignore no quiere decir que no esté.
#[test]
fn se_deshace_aunque_la_ia_lo_haya_puesto_en_gitignore() {
    let (base, sitio) = (repo_de_usar_y_tirar("tropiezo-ignora"), otro_sitio("tropiezo-ignora"));
    pon(&base, "pan.txt", "uno\n");
    guarda_todo(&base, "primero");
    pon(&base, "salida/web.js", "v1\n");
    let mut dos = copias(&sitio, &base, &["Claude", "Pi"]);
    pon(&dos[0].raiz, ".gitignore", "salida/\n");
    pon(&dos[0].raiz, "salida/web.js", "v2\n");
    pon(&dos[1].raiz, "salida/web.js", "v3\n");
    dos[0].llevada = lleva(&dos[0], None).unwrap().llevada;
    dos[1].llevada = lleva(&dos[1], Some(&dos[0])).unwrap().llevada;
    assert_eq!((lee(&base, "salida/web.js").as_str(), base.join(".gitignore").exists()), ("v3\n", false));
    devuelve(&dos[1]).unwrap();
    dos[0].llevada = lleva(&dos[0], None).unwrap().llevada;
    assert_eq!(lee(&base, "salida/web.js"), "v2\n");
    devuelve(&dos[0]).unwrap();
    assert_eq!(lee(&base, "salida/web.js"), "v1\n");
    assert_eq!(pendiente(&base), ["?? salida/web.js"]);
}

/// Sacar un archivo de git sin borrarlo del disco no es borrarlo.
#[test]
fn si_la_ia_lo_saca_de_git_no_se_borra_de_la_carpeta() {
    let (base, _sitio, copia) = sencilla("tropiezo-saca");
    git(&copia.raiz, &["rm", "-q", "--cached", "notas.txt"]);
    pon(&copia.raiz, ".gitignore", "notas.txt\n");
    assert_eq!(mira(&copia).unwrap().foto.tocados.len(), 1);
    lleva(&copia, None).unwrap();
    assert_eq!(lee(&base, "notas.txt"), "mías\n");
}

/// Git supone que un archivo nuevo en una carpeta que ha cambiado de nombre quería ir a la nueva, y lo da por choque.
#[test]
fn cambiar_el_nombre_a_una_carpeta_no_choca_con_lo_nuevo_de_dentro() {
    let (base, sitio) = (repo_de_usar_y_tirar("tropiezo-renombra"), otro_sitio("tropiezo-renombra"));
    (1..=4).for_each(|n| pon(&base, &format!("src/{n}.txt"), &format!("parte {n}\nigual\nigual\n")));
    guarda_todo(&base, "primero");
    let mut copia = copias(&sitio, &base, &["Claude"]).remove(0);
    fs::rename(copia.raiz.join("src"), copia.raiz.join("lib")).unwrap();
    pon(&base, "src/mío.txt", "hecho mientras\n");
    copia.llevada = lleva(&copia, None).unwrap().llevada;
    assert!(base.join("lib/1.txt").exists() && base.join("src/mío.txt").exists());
    pon(&base, "lib/también mío.txt", "hecho después\n");
    devuelve(&copia).unwrap();
    assert!(base.join("src/1.txt").exists() && base.join("lib/también mío.txt").exists());
}

/// Lo que haya guardado en su rama y no esté en la carpeta también se pierde.
#[test]
fn lo_guardado_en_su_rama_cuenta() {
    let (base, _sitio, copia) = sencilla("tropiezo-rama");
    pon(&copia.raiz, "pan.txt", "de la IA\n");
    guarda_todo(&copia.raiz, "La IA lo guarda");
    git(&copia.raiz, &["switch", "-q", "--detach", &copia.base]);
    let visto = que_lleva(&copia).unwrap();
    assert_eq!((visto.sin_llevar, visto.guardados), (0, 1));
    // Si sigue en otra rama, no se pierde.
    git(&base, &["branch", "la-guardo", &copia.rama]);
    assert_eq!(que_lleva(&copia).unwrap().guardados, 0);
}

/// Lo que está guardado y a la vista ya se cuenta como cambio, y no dos veces.
#[test]
fn lo_guardado_que_se_ve_en_su_carpeta_no_cuenta_dos_veces() {
    let (_base, _sitio, mut copia) = sencilla("tropiezo-rama-vista");
    pon(&copia.raiz, "pan.txt", "de la IA\n");
    guarda_todo(&copia.raiz, "La IA lo guarda");
    let visto = que_lleva(&copia).unwrap();
    assert_eq!((visto.sin_llevar, visto.guardados), (1, 0));
    copia.llevada = lleva(&copia, None).unwrap().llevada;
    let visto = que_lleva(&copia).unwrap();
    assert_eq!((visto.sin_llevar, visto.guardados), (0, 0));
}

// ---------------------------------------------------------------------------------------------
// Every kind of way out

/// Takes away the links a test made, whatever happens, before its folders are removed. `remove_dir` takes a link and
/// nothing behind it, and fails on a folder with something in it.
struct Links(Vec<PathBuf>);

impl Drop for Links {
    fn drop(&mut self) {
        for link in self.0.drain(..).rev() {
            fs::remove_dir(link).ok();
        }
    }
}

/// A project with a tracked folder, one copy of it, and a folder that is neither's.
fn with_a_way_out(name: &str) -> (Carpeta, Carpeta, Carpeta, Copia) {
    let (base, sitio) = (repo_de_usar_y_tirar(name), otro_sitio(name));
    let outside = Carpeta::nueva(&format!("{name}-outside"));
    pon(&base, "web/page.md", "page\n");
    guarda_todo(&base, "first");
    pon(&outside, "deep/theirs.md", "theirs\n");
    fs::create_dir_all(outside.join("empty")).unwrap();
    let copy = copias(&sitio, &base, &["Claude"]).remove(0);
    (base, sitio, outside, copy)
}

/// What is behind the links is as it was: nothing gone, emptied or written over.
fn untouched(base: &Path, outside: &Path) {
    assert_eq!(lee(base, "web/page.md"), "page\n");
    assert_eq!(lee(outside, "deep/theirs.md"), "theirs\n");
    assert!(outside.join("empty").is_dir());
    assert_eq!(git(base, &["status", "--porcelain"]), "");
}

#[test]
fn nested_links_links_that_lead_up_and_a_folder_turned_into_one_are_only_taken_away() {
    let (base, sitio, outside, copy) = with_a_way_out("every-link");
    let root = &copy.raiz;
    let mut links = Links(vec![]);
    let mut link = |at: PathBuf, to: &Path| {
        enlaza(&at, to);
        links.0.push(at);
    };
    fs::create_dir_all(root.join("a/b/c")).unwrap();
    link(root.join(r"a\b\c\deep"), &outside);
    // Back up to the copy itself, and to all that holds it: round and round for whoever goes in.
    link(root.join(r"a\b\up"), root);
    link(root.join(r"a\all-of-them"), &sitio);
    link(root.join("the-project"), &base);
    // The folder git follows is now a way into the real one.
    fs::remove_dir_all(root.join("web")).unwrap();
    link(root.join("web"), &base.join("web"));
    // And one that only Windows can name, so that git cannot finish on its own.
    fs::write(tal_cual(root).join("a").join("nul"), "x\n").unwrap();
    let seen = que_lleva(&copy).unwrap();
    assert_eq!(quita_de(&sitio, &copy, &seen).unwrap(), None);
    assert!(!copy.raiz.exists());
    untouched(&base, &outside);
}

#[test]
fn a_copy_whose_folder_has_become_a_link_loses_only_the_link() {
    let (base, sitio, outside, copy) = with_a_way_out("copy-is-a-link");
    let seen = que_lleva(&copy).unwrap();
    fs::remove_dir_all(&copy.raiz).unwrap();
    let _links = Links(vec![copy.raiz.clone()]);
    enlaza(&copy.raiz, &base);
    // Removing it says it is not kiri's: it leads out of where copies are.
    assert!(quita_de(&sitio, &copy, &seen).is_err());
    untouched(&base, &outside);
    assert!(copy.raiz.symlink_metadata().is_ok());
    // Undoing a half-made one takes the link and nothing behind it.
    deshaz(&copy).unwrap();
    assert!(copy.raiz.symlink_metadata().is_err());
    untouched(&base, &outside);
}

#[test]
fn a_link_where_the_leftovers_are_put_together_is_only_taken_away() {
    let (base, sitio, outside, copy) = with_a_way_out("leftovers-link");
    // Git no longer knows the copy and what was being removed is noted: the path that builds it again beside itself.
    pon(&base, ".git/kiri/claude-1/quitando.json", &format!(r#"{{"punta":"{}"}}"#, copy.base));
    let pointer = fs::read_to_string(copy.raiz.join(".git")).unwrap();
    fs::remove_dir_all(pointer.trim().strip_prefix("gitdir: ").unwrap()).unwrap();
    fs::remove_file(copy.raiz.join(".git")).unwrap();
    let beside = copy.raiz.with_extension("resto");
    let _links = Links(vec![beside.clone()]);
    enlaza(&beside, &outside);
    assert_eq!(quita_de(&sitio, &copy, &que_lleva(&copy).unwrap()).unwrap(), None);
    assert!(!copy.raiz.exists() && beside.symlink_metadata().is_err());
    untouched(&base, &outside);
}

/// Symbolic links ask for developer mode or an administrator: without them there is nothing to try.
#[test]
fn symbolic_links_in_a_copy_are_only_taken_away() {
    let (base, sitio, outside, copy) = with_a_way_out("symlinks");
    let folder = std::os::windows::fs::symlink_dir(&*outside, copy.raiz.join("shortcut"));
    let file = std::os::windows::fs::symlink_file(outside.join("deep/theirs.md"), copy.raiz.join("one.md"));
    if folder.is_err() || file.is_err() {
        println!("Windows does not let this account make symbolic links: {:?}", folder.err());
        return;
    }
    assert_eq!(quita_de(&sitio, &copy, &que_lleva(&copy).unwrap()).unwrap(), None);
    untouched(&base, &outside);
}

/// A project whose `web` is a way out to another folder, tracked through it, and one copy of it where `web` is its own.
fn with_web_elsewhere(name: &str) -> (Carpeta, Carpeta, Carpeta, Links, Copia) {
    let (base, sitio) = (repo_de_usar_y_tirar(name), otro_sitio(name));
    let outside = Carpeta::nueva(&format!("{name}-outside"));
    for file in ["a.txt", "b.txt", "c.txt"] {
        pon(&outside, file, "theirs\n");
    }
    let links = Links(vec![base.join("web")]);
    enlaza(&base.join("web"), &outside);
    pon(&base, "pan.txt", "one\n");
    guarda_todo(&base, "first");
    let copy = copias(&sitio, &base, &["Claude"]).remove(0);
    (base, sitio, outside, links, copy)
}

/// Nothing taken out of the folder behind the link, nothing put in it, and the link still there.
fn all_as_it_was(base: &Path, outside: &Path) {
    for file in ["a.txt", "b.txt", "c.txt"] {
        assert_eq!(lee(outside, file), "theirs\n", "{file}");
    }
    assert_eq!(std::fs::read_dir(outside).unwrap().count(), 3);
    assert!(base.join("web").symlink_metadata().unwrap().is_symlink(), "the link has gone");
    assert_eq!(lee(base, "pan.txt"), "one\n");
}

#[test]
fn keeping_a_copy_touches_nothing_when_a_change_is_behind_a_link() {
    for (name, gone) in [("keep-link-one", &["a.txt"][..]), ("keep-link-two", &["a.txt", "b.txt"])] {
        let (base, _sitio, outside, _links, copy) = with_web_elsewhere(name);
        for file in gone {
            fs::remove_file(copy.raiz.join("web").join(file)).unwrap();
        }
        pon(&copy.raiz, "web/new.txt", "new\n");
        pon(&copy.raiz, "pan.txt", "two\n");
        let said = porque(super::lleva(&copy, None));
        assert!(said.contains("web/a.txt") && said.contains("another folder"), "{said}");
        all_as_it_was(&base, &outside);
    }
}

#[test]
fn an_ignored_link_as_what_is_installed_does_not_stop_keeping() {
    let (base, sitio) = (repo_de_usar_y_tirar("keep-ignored-link"), otro_sitio("keep-ignored-link"));
    let outside = Carpeta::nueva("keep-ignored-link-outside");
    pon(&outside, "tool/index.js", "1\n");
    pon(&base, ".gitignore", "node_modules/\n");
    pon(&base, "pan.txt", "one\n");
    guarda_todo(&base, "first");
    let _links = Links(vec![base.join("node_modules")]);
    enlaza(&base.join("node_modules"), &outside);
    let copy = copias(&sitio, &base, &["Claude"]).remove(0);
    pon(&copy.raiz, "pan.txt", "two\n");
    super::lleva(&copy, None).unwrap();
    assert_eq!(lee(&base, "pan.txt"), "two\n");
    assert_eq!(lee(&outside, "tool/index.js"), "1\n");
}

#[test]
fn taking_a_copy_out_touches_nothing_when_its_folder_has_become_a_link() {
    let (base, sitio) = (repo_de_usar_y_tirar("take-out-link"), otro_sitio("take-out-link"));
    let outside = Carpeta::nueva("take-out-link-outside");
    pon(&base, "web/a.txt", "one\n");
    guarda_todo(&base, "first");
    let mut copy = copias(&sitio, &base, &["Claude"]).remove(0);
    pon(&copy.raiz, "web/a.txt", "two\n");
    pon(&copy.raiz, "web/new.txt", "new\n");
    copy.llevada = super::lleva(&copy, None).unwrap().llevada;
    // Since then `web` leads elsewhere, where the same names say the same.
    pon(&outside, "a.txt", "two\n");
    pon(&outside, "new.txt", "new\n");
    fs::rename(base.join("web"), base.join("web-before")).unwrap();
    let _links = Links(vec![base.join("web")]);
    enlaza(&base.join("web"), &outside);
    let said = porque(devuelve(&copy));
    assert!(said.contains("another folder"), "{said}");
    assert_eq!([lee(&outside, "a.txt"), lee(&outside, "new.txt")], ["two\n", "new\n"]);
    assert!(base.join("web").symlink_metadata().unwrap().is_symlink());
}
