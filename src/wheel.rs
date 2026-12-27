//! Tepsi simgesi üzerinde fare tekerleği.
//!
//! Windows tepsi simgelerine tekerlek iletisi göndermez. Bu yüzden düşük seviyeli
//! fare kancası YALNIZCA imleç simgenin üzerindeyken kurulur ve ayrılır ayrılmaz
//! kaldırılır; diğer zamanlarda (ör. oyun sırasında) hiçbir yük yoktur.
//! Her şey ana (arayüz) iş parçacığında çalışır.

use std::cell::Cell;

use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetCursorPos, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, MSLLHOOKSTRUCT,
    WH_MOUSE_LL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
};

use crate::osd;
use crate::usb_watcher::Waker;

/// Bir tekerlek çentiği (WHEEL_DELTA). Dokunmatik yüzeyler daha küçük parçalar yollar.
const NOTCH: i32 = 120;

/// Simgenin ekran dikdörtgeni (fiziksel piksel): sol, üst, sağ, alt.
type Area = (i32, i32, i32, i32);

thread_local! {
    static HOOK: Cell<Option<HHOOK>> = const { Cell::new(None) };
    static AREA: Cell<Area> = const { Cell::new((0, 0, 0, 0)) };
    static WAKER: Cell<Option<Waker>> = const { Cell::new(None) };
    static DELTA: Cell<i32> = const { Cell::new(0) };
}

fn contains(area: Area, p: POINT) -> bool {
    p.x >= area.0 && p.y >= area.1 && p.x < area.2 && p.y < area.3
}

/// İmleç simgenin üzerinde: kancayı (yoksa) kur.
pub fn arm(area: Area, waker: Waker) {
    AREA.set(area);
    WAKER.set(Some(waker));
    if HOOK.get().is_some() {
        return;
    }
    // SAFETY: geri çağırım bu modülde; ileti döngüsü olan iş parçacığında kuruluyor.
    unsafe {
        let module = GetModuleHandleW(None).ok().map(Into::into);
        HOOK.set(SetWindowsHookExW(WH_MOUSE_LL, Some(hook), module, 0).ok());
    }
}

/// Kancayı kaldır. Tekrar çağrılması zararsızdır.
pub fn disarm() {
    if let Some(handle) = HOOK.take() {
        // SAFETY: tanıtıcı SetWindowsHookExW'den geldi ve bir kez kaldırılıyor.
        unsafe {
            let _ = UnhookWindowsHookEx(handle);
        }
        DELTA.set(0);
        osd::hide();
    }
}

/// Kanca kurulu ve imleç hâlâ simgenin üzerinde mi?
pub fn hovering() -> bool {
    let mut cursor = POINT::default();
    // SAFETY: geçerli bir POINT'e yazılır.
    let known = unsafe { GetCursorPos(&mut cursor) }.is_ok();
    HOOK.get().is_some() && known && contains(AREA.get(), cursor)
}

/// Biriken tam çentik sayısı (yukarı pozitif).
pub fn take_steps() -> i32 {
    let delta = DELTA.get();
    DELTA.set(delta % NOTCH);
    delta / NOTCH
}

/// Kanca tüm sistemin fare girişini bekletir: burada yalnızca sayı topla.
unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: WH_MOUSE_LL için lParam geçerli bir MSLLHOOKSTRUCT gösterir.
        let data = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
        let inside = contains(AREA.get(), data.pt);
        match wp.0 as u32 {
            WM_MOUSEWHEEL if inside => {
                // Üst 16 bit işaretli tekerlek miktarıdır.
                let amount = i32::from((data.mouseData >> 16) as u16 as i16);
                DELTA.set(DELTA.get() + amount);
                if let Some(w) = WAKER.get() {
                    w.wake();
                }
            }
            WM_MOUSEMOVE if !inside => disarm(),
            _ => {}
        }
    }
    // SAFETY: olayı zincirdeki sonraki alıcıya değiştirmeden aktar.
    unsafe { CallNextHookEx(None, code, wp, lp) }
}
