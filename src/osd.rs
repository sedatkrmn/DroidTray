//! Ses geri bildirimi (orta tık ve tekerlek): imlecin üstünde, görev çubuğunun hemen yukarısında
//! kısa süre görünen koyu bilgi kutusu.
//!
//! Standart tepsi ipucu bu sırada boşaltılır; tek görünen kutu budur.
//! Pencere yalnızca gösterilirken var olur; odak almaz ve tıklamaları geçirir.
//! Her şey ana (arayüz) iş parçacığında çalışır.

use std::cell::{Cell, RefCell};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, GetDC,
    GetMonitorInfoW, InvalidateRect, MonitorFromPoint, ReleaseDC, SelectObject, SetBkMode,
    SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DT_CALCRECT, DT_CENTER,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HFONT, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos, IsWindowVisible,
    KillTimer, RegisterClassW, SetLayeredWindowAttributes, SetTimer, SetWindowPos, HWND_TOPMOST,
    LWA_ALPHA, SWP_NOACTIVATE, SWP_SHOWWINDOW, WM_DESTROY, WM_PAINT, WM_TIMER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const DURATION_MS: u32 = 1200;
const TIMER_ID: usize = 1;
const CLASS: PCWSTR = w!("WaveTrayOsd");
// COLORREF düzeni 0x00BBGGRR.
const BACKGROUND: COLORREF = COLORREF(0x002C_2C2C);
const FOREGROUND: COLORREF = COLORREF(0x00FF_FFFF);

thread_local! {
    static WINDOW: Cell<Option<HWND>> = const { Cell::new(None) };
    static TEXT: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
}

/// Kutuyu gösterir (açıksa metni yeniler) ve 1,2 sn sayacını baştan başlatır.
pub fn show(text: &str) {
    TEXT.with_borrow_mut(|t| *t = text.encode_utf16().collect());
    // SAFETY: pencere bu iş parçacığında oluşturulup burada yönetiliyor.
    unsafe {
        let Some(window) = WINDOW.get().or_else(|| create()) else {
            return;
        };
        place(window);
        let _ = InvalidateRect(Some(window), None, true);
        SetTimer(Some(window), TIMER_ID, DURATION_MS, None);
    }
}

unsafe fn create() -> Option<HWND> {
    let instance = GetModuleHandleW(None).ok()?;
    // İkinci kayıt zararsız biçimde başarısız olur.
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        lpszClassName: CLASS,
        ..Default::default()
    });
    let window = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
        CLASS,
        w!("WaveTray"),
        WS_POPUP,
        0,
        0,
        0,
        0,
        None,
        None,
        Some(instance.into()),
        None,
    )
    .ok()?;
    let _ = SetLayeredWindowAttributes(window, COLORREF(0), 245, LWA_ALPHA);
    // Windows 11'de yuvarlak köşe; eski sürümlerde yok sayılır.
    let corner = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(
        window,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        std::ptr::from_ref(&corner).cast(),
        size_of_val(&corner) as u32,
    );
    WINDOW.set(Some(window));
    Some(window)
}

unsafe fn font(window: HWND) -> HFONT {
    let height = -scaled(window, 14);
    CreateFontW(
        height,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        0,
        w!("Segoe UI"),
    )
}

/// 96 DPI'daki pikseli pencerenin ölçeğine çevirir.
unsafe fn scaled(window: HWND, value: i32) -> i32 {
    value * GetDpiForWindow(window).max(96) as i32 / 96
}

/// Metne göre boyutlandırır; imlecin hizasında, çalışma alanının altına koyar.
unsafe fn place(window: HWND) {
    let mut cursor = POINT::default();
    let _ = GetCursorPos(&mut cursor);
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = GetMonitorInfoW(
        MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST),
        &mut monitor,
    );
    let area = monitor.rcWork;

    // Ölçek imlecin ekranına göre olsun diye yeni pencereyi önce oraya taşı.
    // Açık kutuya dokunma: her tekerlek çentiğinde titrer.
    if !IsWindowVisible(window).as_bool() {
        let _ = SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            area.left,
            area.top,
            0,
            0,
            SWP_NOACTIVATE,
        );
    }
    let mut size = RECT::default();
    let dc = GetDC(Some(window));
    let font = font(window);
    let old = SelectObject(dc, font.into());
    TEXT.with_borrow_mut(|text| {
        DrawTextW(
            dc,
            text,
            &mut size,
            DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
        );
    });
    SelectObject(dc, old);
    let _ = DeleteObject(font.into());
    ReleaseDC(Some(window), dc);

    let width = size.right - size.left + scaled(window, 32);
    let height = size.bottom - size.top + scaled(window, 20);
    let margin = scaled(window, 12);
    let max_x = (area.right - width - margin).max(area.left + margin);
    let x = (cursor.x - width / 2).clamp(area.left + margin, max_x);
    // Görev çubuğu üstteyse kutu üstte, değilse altta.
    let y = if cursor.y < area.top {
        area.top + margin
    } else {
        area.bottom - height - margin
    };
    let _ = SetWindowPos(
        window,
        Some(HWND_TOPMOST),
        x,
        y,
        width,
        height,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
}

unsafe fn paint(window: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(window, &mut ps);
    let mut rect = RECT::default();
    let _ = GetClientRect(window, &mut rect);
    let brush = CreateSolidBrush(BACKGROUND);
    FillRect(dc, &rect, brush);
    let _ = DeleteObject(brush.into());

    let font = font(window);
    let old = SelectObject(dc, font.into());
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, FOREGROUND);
    TEXT.with_borrow_mut(|text| {
        DrawTextW(
            dc,
            text,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    });
    SelectObject(dc, old);
    let _ = DeleteObject(font.into());
    let _ = EndPaint(window, &ps);
}

unsafe extern "system" fn wndproc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => paint(window),
        WM_TIMER => {
            let _ = KillTimer(Some(window), TIMER_ID);
            let _ = DestroyWindow(window);
        }
        WM_DESTROY => WINDOW.set(None),
        _ => return DefWindowProcW(window, msg, wp, lp),
    }
    LRESULT(0)
}
