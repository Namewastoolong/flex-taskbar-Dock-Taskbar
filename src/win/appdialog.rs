//! Modal dialog for adding or editing a custom app, and for looking at the
//! command behind any app without being able to change it.

use super::ui::{self, scale, wide};
use super::{app, panel};
use crate::config::CustomApp;
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, GetSysColorBrush, HBRUSH, HFONT};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NODEREFERENCELINKS, OPENFILENAMEW,
};
use windows::Win32::UI::Controls::{BST_CHECKED, BST_UNCHECKED, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetKeyState, SetFocus, VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, ES_AUTOHSCROLL, ES_MULTILINE, ES_READONLY, GetMessageW, GetNextDlgTabItem,
    GetWindowRect, IDCANCEL, IDOK, IsDialogMessageW, MSG, PostQuitMessage, RegisterClassW, SW_SHOW, SWP_NOZORDER,
    SendMessageW, SetForegroundWindow, SetWindowPos, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_CLOSE, WM_COMMAND, WM_COPY, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC,
    WM_ERASEBKGND, WM_KEYDOWN, WM_NOTIFY, WM_PAINT, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN,
    WS_EX_DLGMODALFRAME, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::{PCWSTR, PWSTR};

const NAME: u16 = 10;
const TARGET: u16 = 11;
const BROWSE: u16 = 12;
const ARGS: u16 = 13;
const DIR: u16 = 14;
const ADMIN: u16 = 15;
const KIND: u16 = 16;
const COMMAND: u16 = 17;
const COPY: u16 = 18;

struct Dialog {
    controls: HashMap<u16, HWND>,
    result: Option<CustomApp>,
    /// Only showing an app: nothing can be typed, and there is no result.
    view: bool,
    done: bool,
}

thread_local! {
    static DIALOG: RefCell<Option<Dialog>> = const { RefCell::new(None) };
}

fn ctl(id: u16) -> HWND {
    DIALOG.with(|d| d.borrow().as_ref().and_then(|d| d.controls.get(&id).copied()).unwrap_or_default())
}

/// What an app runs, as [`view`] shows it.
pub struct Details {
    pub name: String,
    pub kind: String,
    pub target: String,
    pub args: String,
    pub dir: String,
    pub command: String,
    pub admin: bool,
    /// One of the user's own apps, which *Edit…* can change.
    pub custom: bool,
}

/// What the dialog holds: the fields of a custom app, or an app to look at.
struct Form<'a> {
    title: &'a str,
    subtitle: &'a str,
    /// Label, control id and text of each field.
    fields: Vec<(&'a str, u16, &'a str)>,
    /// The *Run as administrator* box, when there is one.
    admin: Option<bool>,
    hint: &'a str,
    view: bool,
}

/// Shows the dialog and returns the edited fields (id left empty), or `None` if
/// cancelled.
pub fn edit(owner: HWND, initial: &CustomApp, title: &str) -> Option<CustomApp> {
    let form = Form {
        title,
        subtitle: "A program, file, website or shell location to launch from the bar and the menus.",
        fields: vec![
            ("Name", NAME, &initial.name),
            ("Target", TARGET, &initial.target),
            ("Arguments", ARGS, &initial.args),
            ("Start in", DIR, &initial.working_dir),
        ],
        admin: Some(initial.run_as_admin),
        hint: "Target can be a program, a shortcut, any file, a URL (https://…), shell:AppsFolder\\… or a protocol such as ms-settings:. \
               For a browser web app use the browser's proxy exe with --app-id=… in Arguments.",
        view: false,
    };
    show(owner, &form)
}

/// Shows what an app runs. The text can be selected and copied, not changed.
pub fn view(owner: HWND, app: &Details) {
    let mut fields = vec![
        ("Name", NAME, app.name.as_str()),
        ("Type", KIND, &app.kind),
        ("Target", TARGET, &app.target),
        ("Arguments", ARGS, &app.args),
    ];
    if !app.dir.is_empty() {
        fields.push(("Start in", DIR, &app.dir));
    }
    fields.push(("Command", COMMAND, &app.command));
    let form = Form {
        title: "App command",
        subtitle: "What this app runs. For looking at and copying only: nothing here can be changed.",
        fields,
        // Only known for the user's own apps.
        admin: app.custom.then_some(app.admin),
        hint: if app.custom {
            "This is one of your custom apps: the Edit… button under the All apps list changes it."
        } else {
            "This app comes from Windows or a package manager, so its command can't be changed here."
        },
        view: true,
    };
    show(owner, &form);
}

fn show(owner: HWND, form: &Form) -> Option<CustomApp> {
    if DIALOG.with(|d| d.borrow().is_some()) {
        return None; // already open
    }
    let class = wide("FlexTaskbar.AppDialog");
    let title_w = wide(form.title);
    let dpi = ui::dpi_of(owner);
    let s = |v: i32| scale(v, dpi);
    let font: HFONT = ui::message_font(dpi, 1.0);

    let hwnd = unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc_),
            hInstance: app::instance(),
            lpszClassName: PCWSTR(class.as_ptr()),
            hbrBackground: HBRUSH(GetSysColorBrush(COLOR_WINDOW).0),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let mut orc = RECT::default();
        let _ = GetWindowRect(owner, &mut orc);
        let (w, h) = (s(560), s(330));
        let (x, y) =
            ui::keep_on_screen(orc.left + (ui::rect_w(&orc) - w) / 2, orc.top + (ui::rect_h(&orc) - h) / 3, w, h);
        match CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            PCWSTR(class.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            x,
            y,
            w,
            h,
            Some(owner),
            None,
            Some(app::instance()),
            None,
        ) {
            Ok(h) => h,
            Err(_) => return None,
        }
    };

    let mut controls = HashMap::new();
    let pm = panel::metrics(dpi);
    let card_w = s(560);
    let (lx, rh) = (pm.margin + pm.pad, s(26));
    let fx = lx + s(100);
    let fw = pm.margin + card_w - pm.pad - fx;
    let card_top = pm.header;
    let mut y = pm.content_top(card_top, false);
    let mut add = |id: u16, class: &str, text: &str, style: WINDOW_STYLE, x: i32, yy: i32, w: i32, h: i32| {
        let c = ui::child(hwnd, class, text, WS_CHILD | WS_VISIBLE | style, WINDOW_EX_STYLE(0), id);
        unsafe {
            let _ = SetWindowPos(c, None, x, yy, w, h, SWP_NOZORDER);
        }
        ui::set_font(c, font);
        if id != 0 {
            controls.insert(id, c);
        }
        c
    };
    let read_only = if form.view { ES_READONLY } else { 0 };
    let edit_style = WS_TABSTOP | WS_BORDER | WINDOW_STYLE((ES_AUTOHSCROLL | read_only) as u32);
    let label_style = ui::SS_LABEL;
    for &(label, id, value) in &form.fields {
        let browse = id == TARGET && !form.view;
        add(0, "STATIC", label, label_style, lx, y + s(4), fx - lx - s(6), s(20));
        let w = if browse { fw - s(90) } else { fw };
        // The whole command wraps, so a long one can be read at a glance.
        let (style, h) = if id == COMMAND {
            (WS_TABSTOP | WS_BORDER | WINDOW_STYLE((ES_MULTILINE | ES_READONLY) as u32), 74)
        } else {
            (edit_style, 24)
        };
        add(id, "EDIT", value, style, fx, y, w, s(h));
        if browse {
            add(
                BROWSE,
                "BUTTON",
                "Browse…",
                WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
                fx + fw - s(84),
                y - s(1),
                s(84),
                rh,
            );
        }
        y += s(h + 10);
    }
    if form.admin.is_some() {
        let style = WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32);
        add(ADMIN, "BUTTON", "Run as administrator", style, fx, y, fw, s(22));
        y += s(30);
    }
    let hint = add(
        0,
        "STATIC",
        form.hint,
        WINDOW_STYLE(0x0080), // SS_NOPREFIX, wrapping
        fx,
        y,
        fw,
        s(50),
    );
    panel::subtle(hwnd, hint);
    y += s(50) + pm.pad;
    let footer = y + pm.margin;
    let right = pm.margin + card_w + pm.margin;
    let by = footer + (pm.footer - rh) / 2;
    let (id, label, style, w) = match form.view {
        true => (COPY, "Copy command", BS_PUSHBUTTON, 124),
        false => (IDOK.0 as u16, "OK", BS_DEFPUSHBUTTON, 96),
    };
    add(id, "BUTTON", label, WS_TABSTOP | WINDOW_STYLE(style as u32), right - pm.margin - s(96 + 6 + w), by, s(w), rh);
    add(
        IDCANCEL.0 as u16,
        "BUTTON",
        if form.view { "Close" } else { "Cancel" },
        WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
        right - pm.margin - s(96),
        by,
        s(96),
        rh,
    );
    panel::set(
        hwnd,
        panel::Page {
            title: form.title.to_string(),
            subtitle: form.subtitle.to_string(),
            cards: vec![panel::Card {
                rect: RECT { left: pm.margin, top: card_top, right: pm.margin + card_w, bottom: y },
                title: "App".into(),
                subtitle: String::new(),
            }],
            footer: Some(footer),
        },
    );
    // Size the window around the page, over its owner.
    unsafe {
        let mut outer = RECT { left: 0, top: 0, right, bottom: footer + pm.footer };
        let _ = windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi(
            &mut outer,
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            false,
            WS_EX_DLGMODALFRAME,
            dpi,
        );
        let (w, h) = (ui::rect_w(&outer), ui::rect_h(&outer));
        let mut orc = RECT::default();
        let _ = GetWindowRect(owner, &mut orc);
        let (x, top) =
            ui::keep_on_screen(orc.left + (ui::rect_w(&orc) - w) / 2, orc.top + (ui::rect_h(&orc) - h) / 3, w, h);
        let _ = SetWindowPos(hwnd, None, x, top, w, h, SWP_NOZORDER);
    }

    panel::apply_theme(hwnd);
    DIALOG.with(|d| *d.borrow_mut() = Some(Dialog { controls, result: None, view: form.view, done: false }));
    let check = if form.admin == Some(true) { BST_CHECKED } else { BST_UNCHECKED };
    unsafe {
        if form.admin.is_some() {
            SendMessageW(ctl(ADMIN), BM_SETCHECK, Some(WPARAM(check.0 as usize)), Some(LPARAM(0)));
            let _ = EnableWindow(ctl(ADMIN), !form.view);
        }
        let _ = EnableWindow(owner, false);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(ctl(if form.view { COMMAND } else { NAME })));
        if form.view {
            select_all(ctl(COMMAND));
        }
    }

    // Modal loop.
    let mut msg = MSG::default();
    loop {
        if DIALOG.with(|d| d.borrow().as_ref().is_none_or(|d| d.done)) {
            break;
        }
        let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if r.0 <= 0 {
            unsafe { PostQuitMessage(msg.wParam.0 as i32) }; // let the outer loop see WM_QUIT
            break;
        }
        unsafe {
            if !command_key(hwnd, &msg) && !IsDialogMessageW(hwnd, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    unsafe {
        // Re-enable the owner before destroying, so activation returns to it.
        let _ = EnableWindow(owner, true);
        let _ = DestroyWindow(hwnd);
        let _ = SetForegroundWindow(owner);
    }
    ui::delete_font(font);
    panel::forget(hwnd);
    DIALOG.with(|d| d.borrow_mut().take()).and_then(|d| d.result)
}

fn select_all(edit: HWND) {
    unsafe {
        SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
    }
}

/// Tab, Enter and Esc in the command's box. Having several lines, it asks for
/// every key, which would leave the keyboard stuck in it.
fn command_key(hwnd: HWND, msg: &MSG) -> bool {
    let edit = ctl(COMMAND);
    if msg.message != WM_KEYDOWN || edit.is_invalid() || msg.hwnd != edit {
        return false;
    }
    match msg.wParam.0 as u16 {
        k if k == VK_TAB.0 => unsafe {
            let back = GetKeyState(VK_SHIFT.0 as i32) < 0;
            if let Ok(next) = GetNextDlgTabItem(hwnd, Some(edit), back) {
                let _ = SetFocus(Some(next));
            }
        },
        k if k == VK_ESCAPE.0 || k == VK_RETURN.0 => finish(false, hwnd),
        _ => return false,
    }
    true
}

/// Puts the whole command on the clipboard, by way of its text box.
fn copy_command() {
    let edit = ctl(COMMAND);
    select_all(edit);
    unsafe {
        SendMessageW(edit, WM_COPY, Some(WPARAM(0)), Some(LPARAM(0)));
    }
}

fn finish(ok: bool, hwnd: HWND) {
    // Enter while only looking at an app closes the window.
    let view = DIALOG.with(|d| d.borrow().as_ref().is_some_and(|d| d.view));
    if ok && !view {
        let name = ui::get_text(ctl(NAME)).trim().to_string();
        let target = ui::get_text(ctl(TARGET)).trim().trim_matches('"').to_string();
        if name.is_empty() || target.is_empty() {
            ui::warn(Some(hwnd), "Name and Target are required.");
            return;
        }
        let admin = unsafe { SendMessageW(ctl(ADMIN), BM_GETCHECK, Some(WPARAM(0)), Some(LPARAM(0))).0 }
            == BST_CHECKED.0 as isize;
        let result = CustomApp {
            id: String::new(),
            name,
            target,
            args: ui::get_text(ctl(ARGS)).trim().to_string(),
            working_dir: ui::get_text(ctl(DIR)).trim().trim_matches('"').to_string(),
            run_as_admin: admin,
        };
        DIALOG.with(|d| {
            if let Some(d) = d.borrow_mut().as_mut() {
                d.result = Some(result);
            }
        });
    }
    DIALOG.with(|d| {
        if let Some(d) = d.borrow_mut().as_mut() {
            d.done = true;
        }
    });
}

fn browse(hwnd: HWND) {
    let filter: Vec<u16> =
        "Programs and shortcuts\0*.exe;*.lnk;*.bat;*.cmd;*.url;*.msc\0All files\0*.*\0\0".encode_utf16().collect();
    let mut file = vec![0u16; 1024];
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file.as_mut_ptr()),
        nMaxFile: file.len() as u32,
        // Keep .lnk files as picked: launching the shortcut honours its own arguments.
        Flags: OFN_FILEMUSTEXIST | OFN_NODEREFERENCELINKS,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
        return;
    }
    let path = ui::from_wide(&file);
    ui::set_text(ctl(TARGET), &path);
    if ui::get_text(ctl(NAME)).trim().is_empty() {
        let stem =
            std::path::Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        ui::set_text(ctl(NAME), &stem);
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            match ui::loword(wparam.0) as i32 {
                x if x == IDOK.0 => finish(true, hwnd),
                x if x == IDCANCEL.0 => finish(false, hwnd),
                x if x == BROWSE as i32 => browse(hwnd),
                x if x == COPY as i32 => copy_command(),
                _ => {}
            }
            LRESULT(0)
        }
        WM_PAINT => panel::paint(hwnd),
        WM_ERASEBKGND => LRESULT(1),
        WM_NOTIFY if let Some(r) = panel::custom_draw(lparam) => r,
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => panel::color(hwnd, wparam, lparam),
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => panel::field_color(wparam),
        WM_CLOSE => {
            finish(false, hwnd);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
