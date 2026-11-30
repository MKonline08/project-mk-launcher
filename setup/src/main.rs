//! Project MK Setup: a normal Windows installer for Project MK Launcher.
//! Pick a folder, Install (or Update), Finish. The launcher exe is packed inside this one; the
//! shortcuts, icon and Apps-list entry are made by the installed launcher (`--install-to`), and
//! uninstalling is done from Windows' Apps list.
#![windows_subsystem = "windows"]

use std::cell::RefCell;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_SYSTEM_AWARE};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::Shell::{SHBrowseForFolderW, SHGetPathFromIDListW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static PAYLOAD: &[u8] = include_bytes!(env!("MK_PAYLOAD_PATH"));
const VERSION: &str = env!("MK_VERSION");
const EXE_NAME: &str = "Project MK Launcher.exe";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\ProjectMKLauncher";
const WM_STEP: u32 = WM_APP + 1; // wparam: percent (100 = done, 999 = failed)

const ID_EDIT: i32 = 101;
const ID_BROWSE: i32 = 102;
const ID_NEXT: i32 = 103;
const ID_CANCEL: i32 = 104;
const ID_LAUNCH: i32 = 105;

const DARK: (u8, u8, u8) = (20, 16, 38);
const GOLD: (u8, u8, u8) = (242, 200, 120);

static STATUS: Mutex<String> = Mutex::new(String::new());

#[derive(Default, Clone)]
struct Ui {
    hwnd: HWND,
    scale: f32,
    page: u8,
    font: HFONT,
    font_big: HFONT,
    font_small: HFONT,
    white: HBRUSH,
    dark: HBRUSH,
    // page 0
    intro: HWND,
    label: HWND,
    edit: HWND,
    browse: HWND,
    info: HWND,
    // page 1
    status: HWND,
    progress: HWND,
    // page 2
    done: HWND,
    launch: HWND,
    // buttons
    next: HWND,
    cancel: HWND,
    /// installed already: (folder, version)
    existing: Option<(PathBuf, String)>,
    dir: PathBuf,
}

thread_local! {
    static UI: RefCell<Ui> = RefCell::new(Ui::default());
}
/// A copy of the window's state. Win32 calls can send messages back into wndproc, so the state is
/// never kept borrowed across one.
fn ui() -> Ui {
    UI.with(|u| u.borrow().clone())
}
fn set_page(p: u8) {
    UI.with(|u| u.borrow_mut().page = p);
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
fn rgb(c: (u8, u8, u8)) -> COLORREF {
    c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16
}
fn set_text(h: HWND, s: &str) {
    unsafe { SetWindowTextW(h, wide(s).as_ptr()) };
}
fn get_text(h: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(h);
        let mut buf = vec![0u16; n as usize + 1];
        let got = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}
fn show(h: HWND, on: bool) {
    unsafe { ShowWindow(h, if on { SW_SHOW } else { SW_HIDE }) };
}

// ------------------------------------------------------------------ install facts
fn reg_get(name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let mut buf = [0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(UNINSTALL_KEY).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut len) };
    (r == 0).then(|| String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)])).filter(|s| !s.is_empty())
}
/// The installed launcher (folder, version), if its exe is still there.
fn existing_install() -> Option<(PathBuf, String)> {
    let dir = PathBuf::from(reg_get("InstallLocation")?);
    dir.join(EXE_NAME).is_file().then(|| (dir, reg_get("DisplayVersion").unwrap_or_default()))
}
fn has_builds(root: &Path) -> bool {
    std::fs::read_to_string(root.join("work").join("launcher-repos.txt"))
        .map(|t| t.lines().map(|l| l.trim().trim_start_matches('\u{feff}')).any(|l| !l.starts_with('#') && l.split('|').count() >= 4))
        .unwrap_or(false)
}
/// The folder an older launcher (before installs) used, with builds in it.
fn old_home() -> Option<PathBuf> {
    let f = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("ProjectMK").join("launcher-home.txt");
    let p = PathBuf::from(std::fs::read_to_string(f).ok()?.trim().trim_start_matches('\u{feff}').trim());
    (!p.as_os_str().is_empty() && has_builds(&p)).then_some(p)
}
fn free_gb(dir: &Path) -> f64 {
    let s = dir.to_string_lossy();
    let root = if s.len() >= 2 && s.as_bytes()[1] == b':' { format!("{}\\", &s[..2]) } else { "C:\\".into() };
    let mut avail = 0u64;
    unsafe { GetDiskFreeSpaceExW(wide(&root).as_ptr(), &mut avail, std::ptr::null_mut(), std::ptr::null_mut()) };
    avail as f64 / 1e9
}
fn default_dir() -> PathBuf {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    let mask = unsafe { GetLogicalDrives() };
    let mut best: Option<(char, f64)> = None;
    for l in (0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| (b'A' + i) as char) {
        if unsafe { GetDriveTypeW(wide(&format!("{l}:\\")).as_ptr()) } != 3 {
            continue;
        }
        let free = free_gb(Path::new(&format!("{l}:\\")));
        let score = if l == 'C' { free - 40.0 } else { free };
        if best.is_none_or(|b| score > b.1) {
            best = Some((l, score));
        }
    }
    PathBuf::from(format!("{}:\\Project MK", best.map(|b| b.0).unwrap_or('C')))
}
fn in_onedrive(p: &Path) -> bool {
    let s = p.to_string_lossy().to_lowercase();
    ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"].iter().filter_map(std::env::var_os).any(|o| {
        let o = o.to_string_lossy().to_lowercase();
        !o.is_empty() && s.starts_with(&o)
    }) || s.contains("\\onedrive")
}
fn same_dir(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    n(a) == n(b)
}

// ------------------------------------------------------------------ the install itself
fn hidden(exe: &str, args: &[&str]) -> bool {
    std::process::Command::new(exe).args(args).creation_flags(0x0800_0000).status().is_ok_and(|s| s.success())
}
fn install(dir: &Path, step: &dyn Fn(usize, &str)) -> Result<(), String> {
    step(10, "Closing Project MK Launcher if it is open...");
    for n in ["Project MK Launcher.exe", "Project-MK-Launcher.exe", "project-mk-launcher.exe"] {
        hidden("taskkill", &["/F", "/IM", n]);
    }
    std::thread::sleep(std::time::Duration::from_millis(700));
    step(30, "Copying files...");
    std::fs::create_dir_all(dir).map_err(|e| format!("Could not make the folder {}.\n\n{e}\n\nPick another folder (for example D:\\Project MK).", dir.display()))?;
    let exe = dir.join(EXE_NAME);
    let mut tries = 0;
    while let Err(e) = std::fs::write(&exe, PAYLOAD) {
        tries += 1;
        if tries >= 15 {
            return Err(format!("Could not write {}.\n\n{e}\n\nClose Project MK Launcher and try again, or pick another folder.", exe.display()));
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    let _ = std::fs::remove_file(dir.join(format!("{EXE_NAME}.old")));
    step(70, "Adding the Start menu and desktop shortcuts...");
    if !hidden(&exe.to_string_lossy(), &["--install-to", &dir.to_string_lossy()]) {
        return Err("The launcher was copied, but the shortcuts could not be made.".into());
    }
    step(100, "Done.");
    Ok(())
}

// ------------------------------------------------------------------ window
fn s(v: f32) -> i32 {
    (v * ui().scale).round() as i32
}
unsafe fn child(parent: HWND, class: &str, text: &str, style: u32, x: f32, y: f32, w: f32, h: f32, id: i32, font: HFONT) -> HWND {
    let h = CreateWindowExW(0, wide(class).as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | style, s(x), s(y), s(w), s(h), parent, id as isize as HMENU, GetModuleHandleW(std::ptr::null()), std::ptr::null());
    SendMessageW(h, WM_SETFONT, font as usize, 1);
    h
}
fn font(pt: f32, weight: i32) -> HFONT {
    let px = UI.with(|u| (pt * u.borrow().scale * 96.0 / 72.0).round() as i32);
    unsafe { CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr()) }
}

unsafe fn build(hwnd: HWND) {
    let (f, fb, fs, big) = (font(10.0, 400), font(10.0, 600), font(9.0, 400), font(20.0, 700));
    let (white, dark) = (CreateSolidBrush(rgb((255, 255, 255))), CreateSolidBrush(rgb(DARK)));
    UI.with(|u| {
        let mut u = u.borrow_mut();
        u.hwnd = hwnd;
        u.font = f;
        u.font_big = big;
        u.font_small = fs;
        u.white = white;
        u.dark = dark;
    });
    let (ex, dir) = (ui().existing, ui().dir);
    let intro_text = match &ex {
        Some((d, v)) => format!("Project MK Launcher {v} is installed in {}. Setup will update it to {VERSION}. Your builds, saves and settings stay as they are.", d.display()),
        None => "Setup will install Project MK Launcher on this PC. It adds a Start menu and desktop shortcut, and an entry in Windows' Apps list (that is where you uninstall it).".to_string(),
    };
    let intro = child(hwnd, "STATIC", &intro_text, 0, 32.0, 110.0, 536.0, 60.0, 0, f);
    let label = child(hwnd, "STATIC", "Install folder", 0, 32.0, 184.0, 300.0, 20.0, 0, fb);
    let edit = child(hwnd, "EDIT", &dir.to_string_lossy(), WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32, 32.0, 208.0, 420.0, 28.0, ID_EDIT, f);
    let browse = child(hwnd, "BUTTON", "Browse...", WS_TABSTOP, 462.0, 207.0, 106.0, 30.0, ID_BROWSE, f);
    let info = child(hwnd, "STATIC", "", 0, 32.0, 246.0, 536.0, 44.0, 0, fs);
    let status = child(hwnd, "STATIC", "", 0, 32.0, 140.0, 536.0, 22.0, 0, f);
    let progress = child(hwnd, "msctls_progress32", "", 0, 32.0, 170.0, 536.0, 22.0, 0, f);
    let done = child(hwnd, "STATIC", "", 0, 32.0, 120.0, 536.0, 66.0, 0, f);
    let launch = child(hwnd, "BUTTON", "Start Project MK Launcher now", WS_TABSTOP | BS_AUTOCHECKBOX as u32, 32.0, 196.0, 400.0, 26.0, ID_LAUNCH, f);
    SendMessageW(launch, BM_SETCHECK, BST_CHECKED as usize, 0);
    let next = child(hwnd, "BUTTON", if ex.is_some() { "Update" } else { "Install" }, WS_TABSTOP | BS_DEFPUSHBUTTON as u32, 352.0, 392.0, 104.0, 32.0, ID_NEXT, f);
    let cancel = child(hwnd, "BUTTON", "Cancel", WS_TABSTOP, 464.0, 392.0, 104.0, 32.0, ID_CANCEL, f);
    for h in [status, progress, done, launch] {
        show(h, false);
    }
    UI.with(|u| {
        let mut u = u.borrow_mut();
        (u.intro, u.label, u.edit, u.browse, u.info, u.status, u.progress, u.done, u.launch, u.next, u.cancel) = (intro, label, edit, browse, info, status, progress, done, launch, next, cancel);
    });
    refresh_info();
    SetFocus(next);
}

/// The line under the folder box, and the button's name, for what is typed there.
fn refresh_info() {
    let Ui { edit, info, next, existing, .. } = ui();
    let dir = PathBuf::from(get_text(edit).trim());
    let here = existing.as_ref().is_some_and(|(d, _)| same_dir(d, &dir));
    let msg = if dir.as_os_str().is_empty() {
        "Type or browse to a folder.".to_string()
    } else if in_onedrive(&dir) {
        "That folder is in OneDrive, which would upload every build (about 10 GB each). Pick another folder.".to_string()
    } else if here {
        "Updating the launcher in this folder. Your builds, saves and settings stay.".to_string()
    } else if has_builds(&dir) {
        "Your builds and saves are in this folder: installing here keeps them all.".to_string()
    } else {
        let d = dir.to_string_lossy();
        format!("{:.0} GB free on drive {}. Builds you add go in this folder too, about 10 GB each, so a big drive is best.", free_gb(&dir), d.get(..1).unwrap_or("C"))
    };
    set_text(info, &msg);
    set_text(next, if here { "Update" } else { "Install" });
}

fn browse() {
    let Ui { hwnd, edit, .. } = ui();
    unsafe {
        let title = wide("Pick where Project MK goes (a big drive: builds are about 10 GB each).");
        let bi = BROWSEINFOW {
            hwndOwner: hwnd,
            pidlRoot: std::ptr::null_mut(),
            pszDisplayName: std::ptr::null_mut(),
            lpszTitle: title.as_ptr(),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
            lpfn: None,
            lParam: 0,
            iImage: 0,
        };
        let pidl = SHBrowseForFolderW(&bi);
        if pidl.is_null() {
            return;
        }
        let mut buf = [0u16; 1024];
        let ok = SHGetPathFromIDListW(pidl, buf.as_mut_ptr()) != 0;
        CoTaskMemFree(pidl as *const c_void);
        if !ok {
            return;
        }
        let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
        let p = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
        // a folder that already has other things in it gets a "Project MK" folder inside
        let empty = std::fs::read_dir(&p).map(|mut d| d.next().is_none()).unwrap_or(true);
        let ours = has_builds(&p) || p.join(EXE_NAME).exists() || p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("Project MK"));
        let p = if empty || ours { p } else { p.join("Project MK") };
        set_text(edit, &p.to_string_lossy());
    }
    refresh_info();
}

fn start_install() {
    let u = ui();
    let (hwnd, edit) = (u.hwnd, u.edit);
    let dir = PathBuf::from(get_text(edit).trim());
    let err = |m: &str| unsafe {
        MessageBoxW(hwnd, wide(m).as_ptr(), wide("Project MK Setup").as_ptr(), MB_OK | MB_ICONWARNING);
    };
    if dir.as_os_str().is_empty() || !dir.is_absolute() {
        return err("Pick a folder first, for example D:\\Project MK.");
    }
    if in_onedrive(&dir) {
        return err("That folder is in OneDrive, which would upload every build (about 10 GB each).\n\nPick a folder outside OneDrive, for example D:\\Project MK.");
    }
    UI.with(|x| x.borrow_mut().dir = dir.clone());
    set_page(1);
    for h in [u.intro, u.label, u.edit, u.browse, u.info] {
        show(h, false);
    }
    show(u.status, true);
    show(u.progress, true);
    unsafe {
        EnableWindow(u.next, 0);
        EnableWindow(u.cancel, 0);
        InvalidateRect(hwnd, std::ptr::null(), 1);
    }
    let hw = hwnd as usize;
    std::thread::spawn(move || {
        let step = |pct: usize, msg: &str| {
            *STATUS.lock().unwrap() = msg.to_string();
            unsafe { PostMessageW(hw as HWND, WM_STEP, pct, 0) };
        };
        if let Err(e) = install(&dir, &step) {
            *STATUS.lock().unwrap() = e;
            unsafe { PostMessageW(hw as HWND, WM_STEP, 999, 0) };
        }
    });
}

fn on_step(pct: usize) {
    let msg = STATUS.lock().map(|s| s.clone()).unwrap_or_default();
    let u = ui();
    {
        unsafe {
            if pct == 999 {
                // back to the folder page to try again
                set_page(0);
                show(u.status, false);
                show(u.progress, false);
                for h in [u.intro, u.label, u.edit, u.browse, u.info] {
                    show(h, true);
                }
                EnableWindow(u.next, 1);
                EnableWindow(u.cancel, 1);
                InvalidateRect(u.hwnd, std::ptr::null(), 1);
                MessageBoxW(u.hwnd, wide(&msg).as_ptr(), wide("Project MK Setup").as_ptr(), MB_OK | MB_ICONERROR);
                return;
            }
            set_text(u.status, &msg);
            SendMessageW(u.progress, PBM_SETPOS, pct, 0);
            if pct >= 100 {
                set_page(2);
                show(u.status, false);
                show(u.progress, false);
                let updated = u.existing.as_ref().is_some_and(|(d, _)| same_dir(d, &u.dir));
                set_text(u.done, &format!("Project MK Launcher {VERSION} is {} in {}.\n\nOpen it from the desktop or the Start menu. To remove it, use Windows' Apps list.", if updated { "updated" } else { "installed" }, u.dir.display()));
                show(u.done, true);
                show(u.launch, true);
                set_text(u.next, "Finish");
                SetWindowPos(u.next, std::ptr::null_mut(), s(464.0), s(392.0), 0, 0, SWP_NOSIZE | SWP_NOZORDER);
                EnableWindow(u.next, 1);
                show(u.cancel, false);
                SetFocus(u.next);
            }
        }
    }
    unsafe { InvalidateRect(u.hwnd, std::ptr::null(), 1) };
}

fn finish() {
    let Ui { hwnd, launch, dir, .. } = ui();
    if unsafe { SendMessageW(launch, BM_GETCHECK, 0, 0) } == BST_CHECKED as isize {
        let _ = std::process::Command::new(dir.join(EXE_NAME)).current_dir(&dir).spawn();
    }
    unsafe { DestroyWindow(hwnd) };
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let Ui { dark, white, font_big: fb, font_small: fs, page, .. } = ui();
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    FillRect(hdc, &rc, white);
    let mut head = RECT { left: 0, top: 0, right: rc.right, bottom: s(88.0) };
    FillRect(hdc, &head, dark);
    // gold line under the band
    let gold = CreateSolidBrush(rgb(GOLD));
    let line = RECT { left: 0, top: s(88.0), right: rc.right, bottom: s(90.0) };
    FillRect(hdc, &line, gold);
    DeleteObject(gold);
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, rgb(GOLD));
    let old = SelectObject(hdc, fb);
    head.left = s(32.0);
    head.top = s(16.0);
    let mut t = wide("PROJECT MK");
    DrawTextW(hdc, t.as_mut_ptr(), -1, &mut head, DT_LEFT | DT_SINGLELINE);
    SelectObject(hdc, fs);
    SetTextColor(hdc, rgb((205, 200, 222)));
    head.top = s(54.0);
    let sub = match page {
        0 => format!("Launcher setup  \u{2022}  version {VERSION}"),
        1 => "Installing...".to_string(),
        _ => "All done".to_string(),
    };
    let mut t = wide(&sub);
    DrawTextW(hdc, t.as_mut_ptr(), -1, &mut head, DT_LEFT | DT_SINGLELINE);
    // a thin line above the buttons
    let grey = CreateSolidBrush(rgb((222, 222, 228)));
    let sep = RECT { left: 0, top: s(376.0), right: rc.right, bottom: s(377.0) };
    FillRect(hdc, &sep, grey);
    DeleteObject(grey);
    SelectObject(hdc, old);
    EndPaint(hwnd, &ps);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            build(hwnd);
            0
        }
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wp as HDC;
            SetBkColor(hdc, rgb((255, 255, 255)));
            SetTextColor(hdc, rgb((30, 28, 40)));
            ui().white as LRESULT
        }
        WM_COMMAND => {
            let id = (wp & 0xffff) as i32;
            let code = ((wp >> 16) & 0xffff) as u32;
            let page = ui().page;
            match id {
                ID_EDIT if code == EN_CHANGE => refresh_info(),
                ID_BROWSE => browse(),
                ID_NEXT if page == 0 => start_install(),
                ID_NEXT if page == 2 => finish(),
                ID_CANCEL if page == 0 => {
                    DestroyWindow(hwnd);
                }
                _ => {}
            }
            0
        }
        WM_STEP => {
            on_step(wp);
            0
        }
        WM_CLOSE => {
            // not while files are being copied
            if ui().page != 1 {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let icc = INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_PROGRESS_CLASS | ICC_STANDARD_CLASSES };
        InitCommonControlsEx(&icc);
    }
    let existing = existing_install();
    let dir = existing.as_ref().map(|e| e.0.clone()).or_else(old_home).unwrap_or_else(default_dir);
    UI.with(|u| {
        let mut u = u.borrow_mut();
        u.scale = unsafe { GetDpiForSystem() } as f32 / 96.0;
        u.existing = existing;
        u.dir = dir;
    });
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let class = wide("ProjectMKSetup");
        let icon = LoadIconW(hinst, 1 as _);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: icon,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: icon,
        };
        RegisterClassExW(&wc);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut r = RECT { left: 0, top: 0, right: s(600.0), bottom: s(444.0) };
        AdjustWindowRectEx(&mut r, style, 0, WS_EX_CONTROLPARENT);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let hwnd = CreateWindowExW(WS_EX_CONTROLPARENT, class.as_ptr(), wide("Project MK Setup").as_ptr(), style, (sw - w) / 2, (sh - h) / 2, w, h, std::ptr::null_mut(), std::ptr::null_mut(), hinst, std::ptr::null());
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
