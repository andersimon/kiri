//! Lo poco que hay que pedirle directamente a Windows.

use std::collections::BTreeSet;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::windows::io::AsRawHandle as _;
use std::os::windows::process::{ChildExt as _, CommandExt as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_MORE_DATA, FILETIME, GetLastError, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE, SYSTEMTIME,
};
use windows_sys::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK, JOBOBJECT_BASIC_PROCESS_ID_LIST,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2};
use windows_sys::Win32::System::SystemInformation::IMAGE_FILE_MACHINE_UNKNOWN;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, GetExitCodeProcess, GetProcessTimes, IsWow64Process2, OpenProcess,
    PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, PROCESS_VM_READ,
    QueryFullProcessImageNameW, ResumeThread, TerminateProcess,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetSystemMetrics, IsIconic, SM_SHUTTINGDOWN, SPI_GETCLIENTAREAANIMATION, SW_RESTORE, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SetForegroundWindow, SetWindowPos, ShowWindow, SystemParametersInfoW,
};

/// Si en Windows están quitados los «Efectos de animación».
pub fn sin_animaciones() -> bool {
    let mut si: i32 = 1;
    // SAFETY: con SPI_GETCLIENTAREAANIMATION escribe un BOOL donde se le dice, y `si` lo es.
    let bien = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut si).cast(), 0) };
    bien != 0 && si == 0
}

/// Whether Windows is shutting down or signing out: what ends now has been cut, not finished.
pub fn is_shutting_down() -> bool {
    // SAFETY: it only asks.
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}

/// Unos segundos desde 1970, pasados a la hora de este ordenador. Si Windows no lo dice, se quedan como están.
pub fn de_aqui(segundos: u64) -> u64 {
    /// Windows cuenta desde 1601, de diez millones en diez millones por segundo.
    const DE_1601_A_1970: u64 = 11_644_473_600;
    const POR_SEGUNDO: u64 = 10_000_000;
    let suyo = (segundos + DE_1601_A_1970) * POR_SEGUNDO;
    let (suyo, mut nuestro) = (
        FILETIME { dwLowDateTime: suyo as u32, dwHighDateTime: (suyo >> 32) as u32 },
        FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 },
    );
    // SAFETY: las dos son nuestras y viven hasta que contesta.
    if unsafe { FileTimeToLocalFileTime(&raw const suyo, &raw mut nuestro) } == 0 {
        return segundos;
    }
    let nuestro = (u64::from(nuestro.dwHighDateTime) << 32) | u64::from(nuestro.dwLowDateTime);
    (nuestro / POR_SEGUNDO).saturating_sub(DE_1601_A_1970)
}

/// Trae delante el kiri que ya está abierto.
pub fn trae_el_abierto(titulo: &str) -> bool {
    // Con el tipo de ventana además del título: el Explorador abierto en una carpeta «kiri» se llama igual.
    let [tipo, titulo] = ["Zed::Window", titulo].map(|t| t.encode_utf16().chain([0]).collect::<Vec<u16>>());
    // SAFETY: los dos textos acaban en cero y viven toda la llamada; una ventana que ya no está se ignora.
    unsafe {
        let ventana = FindWindowW(tipo.as_ptr(), titulo.as_ptr());
        if ventana.is_null() {
            return false;
        }
        if IsIconic(ventana) != 0 {
            ShowWindow(ventana, SW_RESTORE);
        }
        SetForegroundWindow(ventana) != 0
    }
}

/// Con lo que Windows llama a una ventana. Cero, si no tiene.
pub fn asa(ventana: &gpui_kit::Window) -> isize {
    match HasWindowHandle::window_handle(ventana).map(|asa| asa.as_raw()) {
        Ok(RawWindowHandle::Win32(asa)) => asa.hwnd.get(),
        _ => 0,
    }
}

/// Para las pruebas: enseña la ventana en ese sitio (izquierda, arriba, ancho y alto), aunque quede
/// fuera de la pantalla, y sin ponerla delante. El motor gráfico no deja abrirla ahí directamente.
pub fn aparta(asa: isize, [x, y, ancho, alto]: [i32; 4]) {
    // SAFETY: si la ventana ya no está, Windows no hace nada.
    unsafe {
        SetWindowPos(
            asa as _,
            std::ptr::null_mut(),
            x,
            y,
            ancho,
            alto,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
        );
    }
}

/// Uno o varios programas y todo lo que hayan abierto, para poder cerrarlos a la vez.
pub struct Atadura(HANDLE);

// SAFETY: es un identificador del sistema: no apunta a memoria nuestra y vale en cualquier hilo.
unsafe impl Send for Atadura {}
unsafe impl Sync for Atadura {}

impl Drop for Atadura {
    fn drop(&mut self) {
        // SAFETY: es suyo y nadie más lo cierra.
        unsafe { CloseHandle(self.0) };
    }
}

impl Atadura {
    /// `hasta_soltarla` es que se cierran solos en cuanto se suelta, aunque sea porque kiri se ha cerrado de golpe.
    fn nueva(hasta_soltarla: bool) -> Self {
        Self::con(hasta_soltarla, JOB_OBJECT_LIMIT_BREAKAWAY_OK)
    }

    /// Lo que abra el programa va por libre.
    fn solo_a_el(hasta_soltarla: bool) -> Self {
        Self::con(hasta_soltarla, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK)
    }

    fn con(hasta_soltarla: bool, deja: u32) -> Self {
        let cierra = if hasta_soltarla { JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE } else { 0 };
        // SAFETY: sin nombre ni permisos especiales; la estructura es la que pide esa llamada.
        unsafe {
            let atadura = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let mut limites: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            // Sin este permiso, a un programa que pide ir por libre Windows no le deja ni abrirse.
            limites.BasicLimitInformation.LimitFlags = cierra | deja;
            SetInformationJobObject(
                atadura,
                JobObjectExtendedLimitInformation,
                (&raw const limites).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            Self(atadura)
        }
    }

    /// Abre un programa atado aquí. Devuelve también una atadura solo para él.
    fn abre(&self, orden: &mut Command, suya: Atadura) -> std::io::Result<(Child, Atadura)> {
        // Nace parado y echa a andar cuando ya está atado: lo que abriera antes se quedaría suelto.
        let mut hijo = orden.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED).spawn()?;
        // SAFETY: los identificadores del programa y de su hilo viven lo que `hijo`.
        let anda = unsafe {
            AssignProcessToJobObject(self.0, hijo.as_raw_handle());
            AssignProcessToJobObject(suya.0, hijo.as_raw_handle());
            ResumeThread(hijo.main_thread_handle().as_raw_handle()) != u32::MAX
        };
        if anda {
            return Ok((hijo, suya));
        }
        let error = std::io::Error::last_os_error();
        hijo.kill().ok();
        Err(error)
    }

    /// Los cierra sin darles tiempo a nada.
    pub fn corta(&self) {
        // SAFETY: es suya y sigue sin soltar.
        unsafe { TerminateJobObject(self.0, 1) };
    }

    /// The numbers of the processes tied here, also those of what they tie in turn. `None` if Windows does not say.
    fn pids(&self) -> Option<Vec<u32>> {
        let mut room = 64;
        while room <= 1 << 16 {
            // The list is as long as is asked for: the single place in the struct is only where it starts.
            let bytes = size_of::<JOBOBJECT_BASIC_PROCESS_ID_LIST>() + room * size_of::<usize>();
            let mut buffer = vec![0usize; bytes.div_ceil(size_of::<usize>())];
            let list = buffer.as_mut_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>();
            // SAFETY: the buffer is ours, aligned for the struct, at least as long as said, and filled with zeros.
            let (ok, total, there) = unsafe {
                let ok = QueryInformationJobObject(
                    self.0,
                    JobObjectBasicProcessIdList,
                    list.cast(),
                    bytes as u32,
                    std::ptr::null_mut(),
                ) != 0;
                if !ok && GetLastError() != ERROR_MORE_DATA {
                    return None;
                }
                (ok, (*list).NumberOfAssignedProcesses as usize, (*list).NumberOfProcessIdsInList as usize)
            };
            if ok && there >= total {
                // SAFETY: it has written that many numbers there, within the buffer.
                let pids = unsafe {
                    std::slice::from_raw_parts((&raw const (*list).ProcessIdList).cast::<usize>(), there.min(room))
                };
                return Some(pids.iter().map(|pid| *pid as u32).collect());
            }
            room = total.max(room) * 2;
        }
        None
    }
}

/// Abre un programa atado a este: al cerrarse kiri, aunque sea de golpe, se cierran él y lo que haya abierto. Con la
/// atadura que devuelve se pueden cerrar antes.
pub fn abre_atado(orden: &mut Command) -> std::io::Result<(Child, Atadura)> {
    TODOS.get_or_init(|| Atadura::nueva(true)).abre(orden, Atadura::nueva(false))
}

/// What closes with kiri.
static TODOS: OnceLock<Atadura> = OnceLock::new();

/// Whether kiri opened that process to close with itself, or something it opened did. What one of those still holds is not
/// held by another program, also when it is on its way out.
pub fn is_ours(pid: u32) -> bool {
    let Some(ours) = TODOS.get() else { return false };
    // SAFETY: the handle is closed right here, and the number that is filled in is of this function.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let mut inside = 0;
        let asked = IsProcessInJob(process, ours.0, &mut inside) != 0;
        CloseHandle(process);
        asked && inside != 0
    }
}

/// Lo mismo, pero lo que abra él no se cierra con kiri ni con él: al entrar con una cuenta es el navegador de la
/// persona, con todas sus pestañas.
pub fn abre_solo(orden: &mut Command) -> std::io::Result<(Child, Atadura)> {
    static SOLOS: OnceLock<Atadura> = OnceLock::new();
    SOLOS.get_or_init(|| Atadura::solo_a_el(true)).abre(orden, Atadura::solo_a_el(false))
}

/// Cierra un proceso, sin darle tiempo a nada.
pub fn cierra(pid: u32) {
    // SAFETY: el identificador se cierra aquí mismo; si ya no está, Windows no da ninguno.
    unsafe {
        let proceso = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !proceso.is_null() {
            TerminateProcess(proceso, 1);
            CloseHandle(proceso);
        }
    }
}

/// Closes the process that started at that moment and everything it has opened, and what those have opened. Windows gives
/// the numbers out again, so each one is only closed if it is still the one that was seen.
pub fn closes_with_its_own(pid: u32, born: u64) {
    if nacio(pid) != Some(born) {
        return;
    }
    // All of them are looked for before any goes: afterwards nobody knows whose they were.
    let mut tree = vec![(pid, born)];
    let mut next = 0;
    while let Some((parent, _)) = tree.get(next).copied() {
        let children = hijos(parent).into_iter().filter_map(|child| Some((child.pid, nacio(child.pid)?)));
        let new: Vec<_> = children.filter(|child| !tree.contains(child)).collect();
        tree.extend(new);
        next += 1;
    }
    for (pid, born) in tree {
        closes_if_still(pid, born);
    }
}

/// Closes a process if it is still the one that started at that moment.
pub fn closes_if_still(pid: u32, born: u64) {
    // SAFETY: the handle is closed right here. While it is open its number is given to nobody else.
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if !process.is_null() {
            if nacio(pid) == Some(born) {
                TerminateProcess(process, 1);
            }
            CloseHandle(process);
        }
    }
}

/// Cuándo arrancó ese proceso, como lo cuenta Windows, si sigue en marcha.
pub fn nacio(numero: u32) -> Option<u64> {
    // SAFETY: el identificador se cierra aquí mismo y los números que se rellenan son de esta función.
    unsafe {
        let proceso = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, numero);
        if proceso.is_null() {
            return None;
        }
        let (mut salida, mut horas) = (0, [FILETIME::default(); 4]);
        let [nace, muere, nucleo, suyo] = &mut horas;
        let bien = GetExitCodeProcess(proceso, &mut salida) != 0
            && GetProcessTimes(proceso, nace, muere, nucleo, suyo) != 0;
        CloseHandle(proceso);
        (bien && salida == STILL_ACTIVE as u32)
            .then_some(u64::from(horas[0].dwHighDateTime) << 32 | u64::from(horas[0].dwLowDateTime))
    }
}

/// One of the processes of a knot, as it runs now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    pub pid: u32,
    /// Which one opened it, as Windows noted it then: that one may be gone, and its number given to another.
    pub parent: u32,
    /// When it started, counted as `now_as_windows` does. `u64::MAX` if Windows does not say.
    pub born: u64,
    /// The name of its file, with its `.exe`.
    pub name: String,
    /// Where that file is, if Windows lets us see it.
    pub path: Option<PathBuf>,
}

/// This moment, as Windows counts when a process started: ten million a second since 1601.
pub fn now_as_windows() -> u64 {
    const FROM_1601_TO_1970: u64 = 11_644_473_600 * 10_000_000;
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    FROM_1601_TO_1970 + (since.as_nanos() / 100) as u64
}

/// Every process still running that is tied to that knot, also the ones whose parent has gone, and those below `root`
/// that broke away from it. `None` if Windows does not say: then nothing is known.
pub fn running(knot: &Atadura, root: u32) -> Option<Vec<Running>> {
    let all = procesos();
    let mut pids: BTreeSet<u32> = knot.pids()?.into_iter().collect();
    let mut below = if nacio(root).is_some() { vec![root] } else { vec![] };
    let mut next = 0;
    while let Some(parent) = below.get(next).copied() {
        let new: Vec<u32> = los_de(parent, all.clone(), nacio).iter().map(|child| child.pid).collect();
        below.extend(new.into_iter().filter(|pid| !below.contains(pid)).collect::<Vec<_>>());
        next += 1;
    }
    pids.extend(below);
    let running = pids.into_iter().filter_map(|pid| {
        // Not in the list any more: it has just ended.
        let (parent, one) = all.iter().find(|(_, one)| one.pid == pid)?;
        let born = nacio(pid).unwrap_or(u64::MAX);
        Some(Running { pid, parent: *parent, born, name: one.programa.clone(), path: file_of(pid) })
    });
    Some(running.collect())
}

/// The memory those processes hold that is theirs alone, in bytes: the sum of their private working sets. One that
/// does not answer (it has just ended) adds nothing, and if none answers it is `None`.
pub fn private_memory(pids: impl IntoIterator<Item = u32>) -> Option<u64> {
    pids.into_iter().filter_map(private_working_set).reduce(|sum, one| sum + one)
}

fn private_working_set(pid: u32) -> Option<u64> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2::default();
    counters.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    // SAFETY: the handle is closed right here. The call is given the size of the structure it fills in, which starts
    // with the fields of the plain one.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let ok = K32GetProcessMemoryInfo(process, (&raw mut counters).cast(), counters.cb) != 0;
        CloseHandle(process);
        ok.then_some(counters.PrivateWorkingSetSize as u64)
    }
}

/// The file a process runs.
fn file_of(pid: u32) -> Option<PathBuf> {
    // SAFETY: the handle is closed right here, and the buffer is as long as said.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut name = vec![0u16; 1 << 15];
        let mut length = name.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut length) != 0;
        CloseHandle(process);
        ok.then(|| std::ffi::OsString::from_wide(&name[..length as usize]).into())
    }
}

/// Reads from a process's own memory where Windows keeps what it was started with: `read` is given where that is and how
/// to fetch from there. Nothing for a 32-bit process, whose own are elsewhere and say something else.
#[cfg(target_pointer_width = "64")]
fn of_its_parameters<T>(pid: u32, read: impl FnOnce(usize, &dyn Fn(usize, *mut u8, usize) -> bool) -> Option<T>) -> Option<T> {
    /// Where a process's block says where its parameters are.
    const PARAMETERS: usize = 0x20;
    // SAFETY: the handle is closed right here. What is read is another process's memory into values of the callers, as
    // long as each, and a read that does not work is checked before anything of it is used.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid);
        if process.is_null() {
            return None;
        }
        let fetch = |at: usize, into: *mut u8, bytes: usize| {
            let mut got = 0;
            ReadProcessMemory(process, at as *const _, into.cast(), bytes, &mut got) != 0 && got == bytes
        };
        let found = (|| {
            let (mut emulated, mut native) = (0, 0);
            if IsWow64Process2(process, &mut emulated, &mut native) == 0 || emulated != IMAGE_FILE_MACHINE_UNKNOWN {
                return None;
            }
            // PROCESS_BASIC_INFORMATION: six fields as wide as a pointer, and the second is where the block is.
            let mut basic = [0usize; 6];
            let size = size_of_val(&basic) as u32;
            let into = basic.as_mut_ptr().cast();
            let told = NtQueryInformationProcess(process, ProcessBasicInformation, into, size, std::ptr::null_mut());
            let mut parameters = 0usize;
            let at = (&raw mut parameters).cast();
            if told != 0 || !fetch(basic[1] + PARAMETERS, at, size_of::<usize>()) {
                return None;
            }
            read(parameters, &fetch)
        })();
        CloseHandle(process);
        found
    }
}

/// The folder a process works in, as it is now. `None` if Windows does not say. There is no call for it: it is read from
/// the process's own memory, where it has been in the same place since Vista on 64 bits (`psutil` reads it there too).
#[cfg(target_pointer_width = "64")]
pub fn works_in(pid: u32) -> Option<PathBuf> {
    const FOLDER: usize = 0x38;
    of_its_parameters(pid, |parameters, fetch| {
        // A UNICODE_STRING: its length in bytes, the room it has, and where it is.
        let (mut length, mut at) = (0u16, 0usize);
        if !fetch(parameters + FOLDER, (&raw mut length).cast(), size_of::<u16>())
            || !fetch(parameters + FOLDER + size_of::<usize>(), (&raw mut at).cast(), size_of::<usize>())
        {
            return None;
        }
        let mut name = vec![0u16; usize::from(length) / 2];
        let bytes = name.len() * 2;
        fetch(at, name.as_mut_ptr().cast(), bytes).then(|| PathBuf::from(std::ffi::OsString::from_wide(&name)))
    })
}

/// What a variable says in a process's environment, as it is now. `None` if Windows does not say, which is not the same
/// as `Some(None)`: the process has no such variable.
#[cfg(target_pointer_width = "64")]
pub fn variable_of(pid: u32, name: &str) -> Option<Option<String>> {
    const ENVIRONMENT: usize = 0x80;
    const ITS_LENGTH: usize = 0x3F0;
    of_its_parameters(pid, |parameters, fetch| {
        let (mut at, mut length) = (0usize, 0usize);
        if !fetch(parameters + ENVIRONMENT, (&raw mut at).cast(), size_of::<usize>())
            || !fetch(parameters + ITS_LENGTH, (&raw mut length).cast(), size_of::<usize>())
            || length > 1 << 22
        {
            return None;
        }
        let mut block = vec![0u16; length / 2];
        let bytes = block.len() * 2;
        fetch(at, block.as_mut_ptr().cast(), bytes).then(|| {
            // One `NAME=value` after another, each ended by a zero.
            block.split(|unit| *unit == 0).find_map(|one| {
                let one = String::from_utf16_lossy(one);
                let (its, value) = one.split_once('=')?;
                its.eq_ignore_ascii_case(name).then(|| value.to_string())
            })
        })
    })
}

/// Un proceso que ha abierto otro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hijo {
    pub pid: u32,
    /// El nombre del archivo, con su `.exe`.
    pub programa: String,
}

/// Los procesos que ha abierto ese y siguen en marcha, del más viejo al más nuevo. Los que hayan
/// abierto ellos no salen: se pregunta por cada uno.
pub fn hijos(pid: u32) -> Vec<Hijo> {
    los_de(pid, procesos(), nacio)
}

/// Todos los que hay ahora mismo, cada uno con el número del que lo abrió.
fn procesos() -> Vec<(u32, Hijo)> {
    let mut todos = vec![];
    // SAFETY: la foto se cierra aquí mismo y la ficha, que dice cuánto mide, es de esta función.
    unsafe {
        let foto = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if foto == INVALID_HANDLE_VALUE {
            return todos;
        }
        let mut ficha = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut hay = Process32FirstW(foto, &mut ficha) != 0;
        while hay {
            let nombre = ficha.szExeFile.split(|letra| *letra == 0).next().unwrap_or_default();
            let programa = String::from_utf16_lossy(nombre);
            todos.push((ficha.th32ParentProcessID, Hijo { pid: ficha.th32ProcessID, programa }));
            hay = Process32NextW(foto, &mut ficha) != 0;
        }
        CloseHandle(foto);
    }
    todos
}

/// Windows reutiliza los números y no corrige el del padre cuando este acaba: quien nació antes que
/// su supuesto padre es de otro que se llamaba igual.
fn los_de(padre: u32, procesos: Vec<(u32, Hijo)>, nacio: impl Fn(u32) -> Option<u64>) -> Vec<Hijo> {
    let Some(el_padre) = nacio(padre) else { return vec![] };
    let mut suyos: Vec<(u64, Hijo)> = procesos
        .into_iter()
        .filter(|(de, _)| *de == padre)
        .filter_map(|(_, hijo)| Some((nacio(hijo.pid).filter(|suyo| *suyo >= el_padre)?, hijo)))
        .collect();
    suyos.sort_by_key(|(cuando, _)| *cuando);
    suyos.into_iter().map(|(_, hijo)| hijo).collect()
}

/// La fecha y la hora del reloj de la persona, para el nombre de un archivo: «2026-12-26-194512».
pub fn fecha_y_hora() -> String {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(hora: *mut SYSTEMTIME);
    }
    let mut hora = SYSTEMTIME::default();
    // SAFETY: solo rellena la estructura que se le da.
    unsafe { GetLocalTime(&mut hora) };
    let SYSTEMTIME { wYear, wMonth, wDay, wHour, wMinute, wSecond, .. } = hora;
    format!("{wYear}-{wMonth:02}-{wDay:02}-{wHour:02}{wMinute:02}{wSecond:02}")
}

/// Lo que le queda libre al disco de esa carpeta, aunque ella aún no exista.
pub fn libre(carpeta: &Path) -> Option<u64> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(carpeta: *const u16, para_mi: *mut u64, total: *mut u64, libre: *mut u64) -> i32;
    }
    let la_que_hay = carpeta.ancestors().find(|carpeta| carpeta.is_dir())?;
    let ruta: Vec<u16> = la_que_hay.as_os_str().encode_wide().chain([0]).collect();
    let mut libre = 0;
    let nada = std::ptr::null_mut();
    // SAFETY: la ruta acaba en cero y vive toda la llamada; lo que no se pide va vacío, como dice Windows.
    let bien = unsafe { GetDiskFreeSpaceExW(ruta.as_ptr(), &raw mut libre, nada, nada) };
    (bien != 0).then_some(libre)
}

/// Mientras haya uno, el ordenador no se duerme solo. La pantalla sí se apaga.
pub struct Despierto;

static DESPIERTOS: AtomicUsize = AtomicUsize::new(0);

impl Despierto {
    pub fn nuevo() -> Self {
        if DESPIERTOS.fetch_add(1, Ordering::Relaxed) == 0 {
            que_no_se_duerma(true);
        }
        Self
    }
}

impl Drop for Despierto {
    fn drop(&mut self) {
        if DESPIERTOS.fetch_sub(1, Ordering::Relaxed) == 1 {
            que_no_se_duerma(false);
        }
    }
}

/// Vale para el hilo que lo pide y mientras viva: aquí, siempre el de la ventana.
fn que_no_se_duerma(si: bool) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(como: u32) -> u32;
    }
    const DESDE_AHORA: u32 = 0x8000_0000;
    const EL_SISTEMA: u32 = 1;
    // SAFETY: solo recibe unas marcas.
    unsafe { SetThreadExecutionState(if si { DESDE_AHORA | EL_SISTEMA } else { DESDE_AHORA }) };
}

#[cfg(test)]
mod pruebas {
    use std::process::{Child, Stdio};
    use std::time::Duration;

    use super::*;

    #[test]
    fn la_hora_de_aqui_es_la_que_dice_windows() {
        let ahora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let de_dia = de_aqui(ahora) % 86_400;
        // «2026-12-27-214005»
        let dicha = fecha_y_hora();
        let hora: u64 = dicha[dicha.len() - 6..].parse().unwrap();
        let dicha = hora / 10_000 * 3_600 + hora / 100 % 100 * 60 + hora % 100;
        // Entre una y otra puede haber cambiado el segundo, y a medianoche, el día.
        assert!((dicha + 86_400 - de_dia) % 86_400 <= 2, "{dicha} y {de_dia}");
    }

    fn hasta_que(se_cumple: impl Fn() -> bool) -> bool {
        (0..100).any(|_| se_cumple() || { std::thread::sleep(Duration::from_millis(50)); false })
    }

    #[test]
    fn it_says_the_folder_a_process_works_in() {
        // Another letter case and another alphabet: it is compared with what kiri opened.
        let folder = std::env::temp_dir().join(format!("kiri-works-in-{} Año 木", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut order = crate::motor::orden_sin_ventana("cmd".as_ref());
        order.args(["/c", "pause"]).current_dir(&folder).stdin(Stdio::piped()).stdout(Stdio::null());
        let mut child = order.spawn().unwrap();
        let said = hasta_que(|| works_in(child.id()).is_some()).then(|| works_in(child.id()).unwrap());
        child.kill().unwrap();
        child.wait().unwrap();
        let real = |path: &std::path::Path| std::fs::canonicalize(path).unwrap();
        assert_eq!(said.map(|said| real(&said)), Some(real(&folder)));
        assert_eq!(works_in(0), None);
        std::fs::remove_dir_all(&folder).ok();
    }

    #[test]
    fn it_says_what_a_variable_says_in_another_process_and_nothing_of_a_32_bit_one() {
        let windows = std::env::var("SystemRoot").unwrap();
        let opens = |cmd: &str| {
            let mut order = crate::motor::orden_sin_ventana(cmd.as_ref());
            order.args(["/c", "pause"]).env("KIRI_TEST_MARK", "Año=木").current_dir(std::env::temp_dir());
            order.stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap()
        };
        let mut child = opens("cmd");
        hasta_que(|| works_in(child.id()).is_some());
        let said = variable_of(child.id(), "kiri_test_mark");
        let without = variable_of(child.id(), "KIRI_TEST_NOTHING");
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(said, Some(Some("Año=木".into())));
        assert_eq!(without, Some(None), "there is none, which is not the same as not knowing");
        // A 32-bit one would answer with the folder of Windows: it is not known, so that it is left alone.
        let mut child = opens(&format!(r"{windows}\SysWOW64\cmd.exe"));
        std::thread::sleep(Duration::from_millis(500));
        let (folder, mark) = (works_in(child.id()), variable_of(child.id(), "KIRI_TEST_MARK"));
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!((folder, mark), (None, None));
    }

    /// Un programa de verdad, sin ventana, que se queda esperando una tecla.
    fn uno_que_espera() -> Child {
        crate::motor::orden_sin_ventana("cmd".as_ref())
            .args(["/c", "pause"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    }

    #[test]
    fn un_proceso_acabado_no_sigue_en_marcha() {
        let mio = nacio(std::process::id()).expect("este está en marcha");
        let mut hijo = uno_que_espera();
        let suyo = nacio(hijo.id()).expect("el hijo está en marcha");
        assert!(suyo >= mio);
        hijo.kill().unwrap();
        hijo.wait().unwrap();
        // Windows aún se acuerda de él, porque aquí se guarda su identificador.
        assert_eq!(nacio(hijo.id()), None);
    }

    #[test]
    fn un_hijo_sale_mientras_esta_en_marcha() {
        let mut hijo = uno_que_espera();
        let suyo = Hijo { pid: hijo.id(), programa: "cmd.exe".into() };
        let con_el = hijos(std::process::id());
        hijo.kill().unwrap();
        hijo.wait().unwrap();
        assert!(con_el.contains(&suyo), "{con_el:?}");
        let sin_el = hijos(std::process::id());
        assert!(!sin_el.contains(&suyo), "{sin_el:?}");
    }

    #[test]
    fn al_soltar_la_atadura_se_cierran_el_programa_y_lo_que_ha_abierto() {
        // Como muchas IA: un programa que solo abre a otro.
        let mut orden = crate::motor::orden_sin_ventana("cmd".as_ref());
        orden.args(["/c", "ping", "-n", "60", "127.0.0.1"]).stdin(Stdio::null()).stdout(Stdio::null());
        let atadura = Atadura::nueva(true);
        let (hijo, _suya) = atadura.abre(&mut orden, Atadura::nueva(false)).unwrap();
        let suyo = hijo.id();
        let el_de_detras = || hijos(suyo).into_iter().find(|hijo| hijo.programa.eq_ignore_ascii_case("ping.exe"));
        assert!(hasta_que(|| el_de_detras().is_some()), "no ha llegado a abrir al otro");
        let detras = el_de_detras().unwrap().pid;
        drop(atadura);
        assert!(hasta_que(|| nacio(suyo).is_none()), "sigue el programa");
        assert!(hasta_que(|| nacio(detras).is_none()), "sigue lo que había abierto");
    }

    #[test]
    fn only_the_process_that_was_seen_is_closed_and_with_it_what_it_opened() {
        let mut order = crate::motor::orden_sin_ventana("cmd".as_ref());
        order.args(["/c", "ping", "-n", "60", "127.0.0.1"]).stdin(Stdio::null()).stdout(Stdio::null());
        let mut parent = order.spawn().unwrap();
        let (pid, born) = (parent.id(), nacio(parent.id()).unwrap());
        let behind = || hijos(pid).into_iter().find(|child| child.programa.eq_ignore_ascii_case("ping.exe"));
        assert!(hasta_que(|| behind().is_some()), "it has not opened the other one");
        let child = behind().unwrap().pid;
        // Another one with the same number is left alone.
        closes_with_its_own(pid, born + 1);
        assert!(nacio(pid).is_some() && nacio(child).is_some());
        closes_with_its_own(pid, born);
        parent.wait().unwrap();
        assert!(hasta_que(|| nacio(child).is_none()), "what it had opened goes on");
    }

    #[test]
    fn al_entrar_con_una_cuenta_el_navegador_que_se_abre_no_se_cierra_con_kiri() {
        let mut orden = crate::motor::orden_sin_ventana("cmd".as_ref());
        orden.args(["/c", "ping", "-n", "60", "127.0.0.1"]).stdin(Stdio::null()).stdout(Stdio::null());
        let solos = Atadura::solo_a_el(true);
        let (hijo, suya) = solos.abre(&mut orden, Atadura::solo_a_el(false)).unwrap();
        let suyo = hijo.id();
        let el_navegador = || hijos(suyo).into_iter().find(|hijo| hijo.programa.eq_ignore_ascii_case("ping.exe"));
        assert!(hasta_que(|| el_navegador().is_some()), "no ha llegado a abrirlo");
        let navegador = el_navegador().unwrap().pid;
        suya.corta();
        drop(solos);
        assert!(hasta_que(|| nacio(suyo).is_none()), "sigue el programa");
        std::thread::sleep(Duration::from_millis(300));
        assert!(nacio(navegador).is_some(), "se ha llevado por delante el navegador");
        cierra(navegador);
        assert!(hasta_que(|| nacio(navegador).is_none()), "no se deja cerrar");
    }

    #[test]
    fn what_runs_in_a_knot_is_listed_also_when_its_parent_has_gone() {
        let knot = Atadura::nueva(true);
        let order = |args: &[&str]| {
            let mut order = crate::motor::orden_sin_ventana("cmd".as_ref());
            order.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            order
        };
        let (child, _own) = knot.abre(&mut order(&["/c", "ping", "-n", "60", "127.0.0.1"]), Atadura::nueva(false)).unwrap();
        let root = child.id();
        let pings = || {
            let all = running(&knot, root).expect("Windows says");
            all.into_iter().filter(|one| one.name.eq_ignore_ascii_case("ping.exe")).collect::<Vec<_>>()
        };
        assert!(hasta_que(|| pings().len() == 1), "{:?}", running(&knot, root));
        // Windows counts when a process started in steps of some milliseconds: well apart from them.
        std::thread::sleep(Duration::from_millis(100));
        let before = now_as_windows();
        std::thread::sleep(Duration::from_millis(100));
        // `start` leaves a ping running, and the cmd that opened it goes at once: nobody is its parent any more.
        let mut left = order(&["/c", "start", "/b", "ping", "-n", "60", "127.0.0.1"]);
        let (mut gone, _its) = knot.abre(&mut left, Atadura::nueva(false)).unwrap();
        gone.wait().unwrap();
        assert!(hasta_que(|| pings().len() == 2), "{:?}", running(&knot, root));
        let pings = pings();
        let of_root = pings.iter().find(|one| one.parent == root).expect("the one below the root");
        let orphan = pings.iter().find(|one| one.parent == gone.id()).expect("the orphan");
        assert!(orphan.born >= before && orphan.born <= now_as_windows(), "{orphan:?} {before}");
        assert!(of_root.born < before, "{of_root:?} {before}");
        assert!(orphan.path.as_ref().is_some_and(|path| path.ends_with("PING.EXE") || path.ends_with("ping.exe")));
        let orphan = orphan.pid;
        drop(knot);
        assert!(hasta_que(|| nacio(root).is_none() && nacio(orphan).is_none()), "they go with the knot");
    }

    #[test]
    fn what_kiri_opens_is_its_own_and_kiri_itself_is_not() {
        let mut order = crate::motor::orden_sin_ventana("cmd".as_ref());
        order.args(["/c", "pause"]).stdin(Stdio::piped()).stdout(Stdio::null());
        let (mut child, knot) = abre_atado(&mut order).unwrap();
        let (mine, outside) = (is_ours(child.id()), uno_que_espera());
        let others = is_ours(outside.id());
        let mut outside = outside;
        knot.corta();
        outside.kill().unwrap();
        child.wait().unwrap();
        outside.wait().unwrap();
        assert!(mine, "what it opened");
        assert!(!others && !is_ours(std::process::id()));
    }

    #[test]
    fn un_numero_reutilizado_no_hereda_los_hijos_de_otro() {
        let proceso = |pid, padre, programa: &str| (padre, Hijo { pid, programa: programa.into() });
        let todos = vec![
            proceso(5, 1, "padre.exe"),
            proceso(9, 5, "el segundo.exe"),
            proceso(7, 5, "el primero.exe"),
            // Nació antes que el 5 de ahora: lo abrió otro que también se llamaba 5.
            proceso(8, 5, "de otro.exe"),
            proceso(6, 5, "ya no está.exe"),
            proceso(4, 7, "nieto.exe"),
        ];
        let nacio = |pid| [(5, 100), (9, 130), (7, 120), (8, 40), (4, 140)].iter().find(|n| n.0 == pid).map(|n| n.1);
        let suyos: Vec<u32> = los_de(5, todos.clone(), nacio).iter().map(|hijo| hijo.pid).collect();
        assert_eq!(suyos, [7, 9]);
        // De uno que ya no está no se sabe cuándo nació: no se le cuenta ninguno.
        assert_eq!(los_de(5, todos, |pid| (pid != 5).then_some(200)), []);
    }

    #[test]
    fn dice_lo_que_queda_libre_en_el_disco() {
        let aqui = std::env::temp_dir();
        assert!(libre(&aqui).unwrap() > 0);
        assert!(libre(&aqui.join("aún no existe").join("ni esta")).unwrap() > 0);
        assert_eq!(libre("Q:/no hay".as_ref()), None);
    }

    #[test]
    fn la_fecha_y_la_hora_valen_para_un_nombre_de_archivo() {
        let ahora = fecha_y_hora();
        let trozos: Vec<u32> = ahora.split('-').filter_map(|trozo| trozo.parse().ok()).collect();
        assert_eq!((ahora.len(), trozos.len()), ("2026-12-26-194512".len(), 4), "{ahora}");
        assert!(trozos[0] >= 2026 && (1..=12).contains(&trozos[1]) && (1..=31).contains(&trozos[2]), "{ahora}");
    }
}
