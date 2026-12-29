//! Küçük giriş kutusu: bellekte kurulan şablonla `DialogBoxIndirectParamW`.
//! Ana iş parçacığında çalışır; kendi ileti döngüsü vardır.

use windows::core::HSTRING;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    DialogBoxIndirectParamW, EndDialog, GetDlgItem, GetDlgItemTextW, GetWindowLongPtrW,
    SendMessageW, SetDlgItemTextW, SetForegroundWindow, SetWindowLongPtrW, SetWindowTextW,
    BS_DEFPUSHBUTTON, DLGTEMPLATE, DS_CENTER, DS_MODALFRAME, DS_SETFONT, DS_SETFOREGROUND,
    ES_AUTOHSCROLL, GWLP_USERDATA, WM_CLOSE, WM_COMMAND, WM_INITDIALOG, WS_BORDER, WS_CAPTION,
    WS_CHILD, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

use crate::i18n::t;

const ID_OK: i32 = 1;
const ID_CANCEL: i32 = 2;
const ID_LABEL: i32 = 100;
const ID_EDIT: i32 = 101;
const EM_SETSEL: u32 = 0x00B1;
// Sistem denetim sınıflarının sıra numaraları.
const BUTTON: u16 = 0x0080;
const EDIT: u16 = 0x0081;
const STATIC: u16 = 0x0082;

struct Context<'a> {
    title: &'a str,
    label: &'a str,
    initial: &'a str,
    /// Geçerliyse true: kutu kapanır.
    valid: &'a dyn Fn(&str) -> bool,
    /// Onay kutusu: odak İptal'de.
    confirm: bool,
    result: Option<String>,
}

/// DLGTEMPLATE ve öğeleri; her öğe 4 baytlık sınırda başlamalıdır.
struct Template(Vec<u16>);

impl Template {
    fn dword(&mut self, v: u32) {
        self.0.extend([v as u16, (v >> 16) as u16]);
    }

    fn item(&mut self, class: u16, style: u32, id: i32, [x, y, cx, cy]: [u16; 4], text: &str) {
        if self.0.len() % 2 != 0 {
            self.0.push(0);
        }
        self.dword(style | WS_CHILD.0 | WS_VISIBLE.0);
        self.dword(0);
        self.0.extend([x, y, cx, cy, id as u16, 0xFFFF, class]);
        self.0.extend(text.encode_utf16());
        self.0.extend([0, 0]); // metin sonu, ek veri yok
    }

    /// Onay kutusu; varsayılan düğme İptal.
    fn confirmation(yes: &str) -> Vec<u32> {
        let mut tpl = Self::header(3, [220, 76]);
        tpl.item(STATIC, 0, ID_LABEL, [8, 8, 204, 40], "");
        tpl.item(BUTTON, WS_TABSTOP.0, ID_OK, [86, 56, 60, 14], yes);
        let cancel = WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32;
        tpl.item(
            BUTTON,
            cancel,
            ID_CANCEL,
            [152, 56, 60, 14],
            t("İptal", "Cancel"),
        );
        tpl.finish()
    }

    fn header(items: u16, [width, height]: [u16; 2]) -> Self {
        let mut tpl = Self(Vec::new());
        let style = WS_POPUP.0
            | WS_CAPTION.0
            | WS_SYSMENU.0
            | (DS_SETFONT | DS_MODALFRAME | DS_CENTER | DS_SETFOREGROUND) as u32;
        tpl.dword(style);
        tpl.dword(0);
        tpl.0.extend([items, 0, 0, width, height]); // öğe sayısı, konum, boyut
        tpl.0.extend([0, 0, 0]); // menü, sınıf, başlık
        tpl.0.push(9);
        tpl.0.extend("Segoe UI\0".encode_utf16());
        tpl
    }

    fn build() -> Vec<u32> {
        let mut tpl = Self::header(4, [180, 66]);
        tpl.item(STATIC, 0, ID_LABEL, [8, 7, 164, 10], "");
        let edit = WS_BORDER.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32;
        tpl.item(EDIT, edit, ID_EDIT, [8, 20, 164, 13], "");
        let ok = WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32;
        tpl.item(BUTTON, ok, ID_OK, [66, 44, 50, 14], t("Tamam", "OK"));
        let cancel = t("İptal", "Cancel");
        tpl.item(BUTTON, WS_TABSTOP.0, ID_CANCEL, [122, 44, 50, 14], cancel);
        tpl.finish()
    }

    fn finish(self) -> Vec<u32> {
        // DWORD hizalı tampona taşı.
        self.0
            .chunks(2)
            .map(|p| u32::from(p[0]) | u32::from(*p.get(1).unwrap_or(&0)) << 16)
            .collect()
    }
}

unsafe extern "system" fn proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    if msg == WM_INITDIALOG {
        SetWindowLongPtrW(window, GWLP_USERDATA, lp.0);
        // SAFETY: lp, `ask` içindeki Context'i gösterir; kutu kapanana kadar yaşar.
        let context = &*(lp.0 as *const Context);
        let _ = SetWindowTextW(window, &HSTRING::from(context.title));
        let _ = SetDlgItemTextW(window, ID_LABEL, &HSTRING::from(context.label));
        let _ = SetDlgItemTextW(window, ID_EDIT, &HSTRING::from(context.initial));
        let _ = SetForegroundWindow(window);
        let focus = if context.confirm { ID_CANCEL } else { ID_EDIT };
        if let Ok(control) = GetDlgItem(Some(window), focus) {
            if !context.confirm {
                SendMessageW(control, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            }
            let _ = SetFocus(Some(control));
        }
        return 0; // odağı biz verdik
    }
    let pointer = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Context;
    // SAFETY: WM_INITDIALOG'da kaydedildi; öncesinde sıfırdır.
    let Some(context) = pointer.as_mut() else {
        return 0;
    };
    let id = (wp.0 & 0xFFFF) as i32;
    if msg == WM_CLOSE || (msg == WM_COMMAND && id == ID_CANCEL) {
        let _ = EndDialog(window, 0);
        return 1;
    }
    if msg == WM_COMMAND && id == ID_OK {
        let mut buffer = [0u16; 64];
        let length = GetDlgItemTextW(window, ID_EDIT, &mut buffer) as usize;
        let text = String::from_utf16_lossy(&buffer[..length]);
        let text = text.trim();
        if (context.valid)(text) {
            context.result = Some(text.to_owned());
            let _ = EndDialog(window, 1);
        } else if let Ok(edit) = GetDlgItem(Some(window), ID_EDIT) {
            SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
        return 1;
    }
    0
}

/// Kutuyu gösterir. Enter onaylar, Esc iptal eder. Geçersiz girişte açık kalır.
pub fn ask(
    title: &str,
    label: &str,
    initial: &str,
    valid: &dyn Fn(&str) -> bool,
) -> Option<String> {
    run(
        &Template::build(),
        Context {
            title,
            label,
            initial,
            valid,
            confirm: false,
            result: None,
        },
    )
}

/// Onay ister. Yalnızca `yes` düğmesine basılırsa true; Enter ve Esc iptaldir.
pub fn confirm(title: &str, message: &str, yes: &str) -> bool {
    let context = Context {
        title,
        label: message,
        initial: "",
        valid: &|_| true,
        confirm: true,
        result: None,
    };
    run(&Template::confirmation(yes), context).is_some()
}

fn run(template: &[u32], mut context: Context) -> Option<String> {
    // SAFETY: şablon ve bağlam çağrı (modal) süresince geçerlidir.
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        DialogBoxIndirectParamW(
            Some(instance.into()),
            template.as_ptr().cast::<DLGTEMPLATE>(),
            None,
            Some(proc),
            LPARAM(std::ptr::from_mut(&mut context) as isize),
        );
    }
    context.result
}
