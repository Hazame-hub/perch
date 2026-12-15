//! Fichiers et commandes : copier des fichiers (comme Ctrl+C dans l'explorateur), les ouvrir, les montrer,
//! lancer un script ou une commande dans un terminal.
use std::path::{Path, PathBuf};

/// Met les fichiers dans le presse-papiers comme l'explorateur (CF_HDROP) : Ctrl+V les colle dans un mail, Teams…
pub fn copy_files(paths: &[PathBuf]) -> bool {
    #[cfg(windows)] { win::copy_files(paths) }
    #[cfg(not(windows))] { let _ = paths; false }
}
/// Ouvre avec l'appli par défaut.
pub fn open(path: &Path) {
    #[cfg(windows)] win::open(path);
    #[cfg(not(windows))] { let _ = path; }
}
/// Ouvre l'explorateur avec le fichier sélectionné.
pub fn reveal(path: &Path) {
    #[cfg(windows)] win::reveal(path);
    #[cfg(not(windows))] { let _ = path; }
}

/// Lance une commande dans un nouveau terminal (Windows Terminal s'il est là, sinon PowerShell) qui reste ouvert.
/// `shell` : "powershell" (défaut) ou "cmd". `cwd` : dossier de départ.
pub fn run_in_terminal(command: &str, shell: &str, cwd: Option<&Path>) -> Result<(), String> {
    #[cfg(windows)] { win::run_in_terminal(command, shell, cwd) }
    #[cfg(not(windows))] { let _ = (command, shell, cwd); Err("hors Windows".into()) }
}

/// Fichier d'historique de PowerShell (PSReadLine), s'il existe.
pub fn ps_history_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    let p = PathBuf::from(base).join(r"Microsoft\Windows\PowerShell\PSReadLine\ConsoleHost_history.txt");
    p.exists().then_some(p)
}

/// Base64 standard (avec « = »).
#[cfg_attr(not(windows), allow(dead_code))]
fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() { out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char); } else { out.push('='); }
        }
    }
    out
}

/// Commande pour `powershell -EncodedCommand` : UTF-16LE puis base64 (aucun souci de guillemets).
#[cfg_attr(not(windows), allow(dead_code))]
fn ps_encoded(command: &str) -> String {
    let bytes: Vec<u8> = command.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64(&bytes)
}

/// wt.exe prend « ; » pour son séparateur de commandes : on l'échappe en « \; ».
#[cfg_attr(not(windows), allow(dead_code))]
fn wt_escape(arg: &str) -> String { arg.replace(';', r"\;") }

#[cfg(windows)]
mod win {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use windows::core::{w, HSTRING};
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT};
    use windows::Win32::UI::Shell::{ShellExecuteW, DROPFILES};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    const CF_HDROP: u32 = 15;
    const DROPEFFECT_COPY: u32 = 1;
    const CREATE_NEW_CONSOLE: u32 = 0x10;

    /// Bloc mémoire déplaçable rempli par `fill` (pointeur vers `len` octets mis à zéro).
    unsafe fn alloc(len: usize, fill: impl FnOnce(*mut u8)) -> Option<HGLOBAL> {
        unsafe {
            let g = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, len).ok()?;
            let p = GlobalLock(g) as *mut u8;
            if p.is_null() { let _ = GlobalFree(Some(g)); return None; }
            fill(p);
            let _ = GlobalUnlock(g);
            Some(g)
        }
    }

    /// Donne le bloc au presse-papiers ; s'il le refuse, on le libère nous-mêmes.
    unsafe fn give(fmt: u32, g: HGLOBAL) -> bool {
        unsafe {
            if SetClipboardData(fmt, Some(HANDLE(g.0))).is_ok() { return true; }
            let _ = GlobalFree(Some(g));
            false
        }
    }

    fn open_clipboard() -> bool {
        for _ in 0..5 { if unsafe { OpenClipboard(None).is_ok() } { return true; } std::thread::sleep(std::time::Duration::from_millis(30)); }
        false
    }

    pub fn copy_files(paths: &[PathBuf]) -> bool {
        if paths.is_empty() { return false; }
        // Liste : chemins absolus UTF-16 terminés par NUL, plus un NUL final.
        let mut list: Vec<u16> = Vec::new();
        for p in paths {
            let abs = std::path::absolute(p).unwrap_or_else(|_| p.clone());
            list.extend(abs.as_os_str().encode_wide());
            list.push(0);
        }
        list.push(0);
        let head = std::mem::size_of::<DROPFILES>();
        unsafe {
            let Some(drop) = alloc(head + list.len() * 2, |p| {
                let df = DROPFILES { pFiles: head as u32, fWide: true.into(), ..Default::default() };
                std::ptr::write_unaligned(p as *mut DROPFILES, df);
                std::ptr::copy_nonoverlapping(list.as_ptr() as *const u8, p.add(head), list.len() * 2);
            }) else { return false };
            let effect = alloc(4, |p| std::ptr::write_unaligned(p as *mut u32, DROPEFFECT_COPY));
            if !open_clipboard() {
                let _ = GlobalFree(Some(drop));
                if let Some(e) = effect { let _ = GlobalFree(Some(e)); }
                return false;
            }
            let _ = EmptyClipboard();
            let ok = give(CF_HDROP, drop);
            if let Some(e) = effect {
                let fmt = RegisterClipboardFormatW(w!("Preferred DropEffect"));
                if fmt == 0 || !ok { let _ = GlobalFree(Some(e)); } else { give(fmt, e); }
            }
            let _ = CloseClipboard();
            ok
        }
    }

    pub fn open(path: &Path) {
        unsafe { let _ = ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(path), None, None, SW_SHOWNORMAL); }
    }

    pub fn reveal(path: &Path) {
        let _ = Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
    }

    /// Cherche un exécutable dans le PATH.
    fn which(name: &str) -> Option<PathBuf> {
        std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.is_file())
    }

    /// wt.exe (alias d'appli : un point d'analyse, d'où symlink_metadata).
    fn wt() -> Option<PathBuf> {
        let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\WindowsApps\wt.exe");
        std::fs::symlink_metadata(&p).is_ok().then_some(p)
    }

    pub fn run_in_terminal(command: &str, shell: &str, cwd: Option<&Path>) -> Result<(), String> {
        let cmd = shell.eq_ignore_ascii_case("cmd");
        // (exécutable, arguments) ; pour cmd la commande passe telle quelle (raw_arg), cmd ne comprend pas \".
        let (exe, args): (PathBuf, Vec<String>) = if cmd {
            (PathBuf::from("cmd.exe"), vec!["/K".into()])
        } else {
            let ps = which("pwsh.exe").unwrap_or_else(|| PathBuf::from("powershell.exe"));
            (ps, vec!["-NoExit".into(), "-EncodedCommand".into(), ps_encoded(command)])
        };
        let mut c;
        if let Some(wt) = wt() {
            c = Command::new(wt);
            c.args(["-w", "new"]);
            if let Some(d) = cwd { c.arg("-d").arg(wt_escape(&d.to_string_lossy())); }
            c.arg(&exe).args(args.iter().map(|a| wt_escape(a)));
            if cmd { c.raw_arg(wt_escape(command)); }
        } else {
            c = Command::new(&exe);
            c.args(&args);
            if cmd { c.raw_arg(command); }
            c.creation_flags(CREATE_NEW_CONSOLE);
        }
        if let Some(d) = cwd { c.current_dir(d); }
        c.spawn().map(|_| ()).map_err(|e| format!("impossible d'ouvrir le terminal : {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn b64() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
    #[test]
    fn ps() { assert_eq!(ps_encoded("dir"), "ZABpAHIA"); }
    #[test]
    fn wt() { assert_eq!(wt_escape("a;b; c"), r"a\;b\; c"); assert_eq!(wt_escape("abc"), "abc"); }
}
