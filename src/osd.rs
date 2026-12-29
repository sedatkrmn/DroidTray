//! Uygulamanın TEK bilgi kutusu: üzerine gelme, orta tık ve tekerlek aynı
//! `show` işlevini kullanır. Windows'un ipucu ve bildirimi kullanılmaz.
//!
//! Katmanlı pencere piksel piksel çizilir; yuvarlak köşe ve 1 px kenarlık
//! Windows 10 ve 11'de aynı görünür. Pencere yalnızca gösterilirken var olur,
//! odak almaz ve tıklamaları geçirir. Her şey ana iş parçacığında çalışır.

use std::cell::Cell;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush, DeleteDC, DeleteObject,
    DrawTextW, FillRect, GdiFlush, GetMonitorInfoW, GetTextFaceW, MonitorFromPoint,
    MonitorFromWindow, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER,
    BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, HDC, HFONT, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY, OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetCursorPos, GetForegroundWindow, KillTimer, RegisterClassW,
    SetTimer, SetWindowPos, ShowWindow, UpdateLayeredWindow, HWND_TOPMOST, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, ULW_ALPHA, WM_TIMER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

// 96 DPI ölçüleri.
const HEIGHT: i32 = 32;
const PADDING: i32 = 14;
const RADIUS: i32 = 9;
const MARGIN: i32 = 12;
/// 9,5 punto (ondalık olarak saklanır).
const FONT_TENTH_POINTS: i32 = 95;
/// Gri tonlar: #2B2B2B zemin, #383838 kenarlık.
const BACKGROUND: u8 = 0x2B;
const BORDER: u8 = 0x38;

const CLASS: PCWSTR = w!("DroidTrayOsd");

thread_local! {
    static WINDOW: Cell<Option<HWND>> = const { Cell::new(None) };
    static SHOWN: Cell<bool> = const { Cell::new(false) };
    static BLOCKED: Cell<bool> = const { Cell::new(false) };
    static PINNED: Cell<Pin> = const { Cell::new(Pin::No) };
}

const FLASH_MS: u32 = 2000;

/// Simgeden bağımsız mesajlar: `hide` bunları kapatmaz.
#[derive(Clone, Copy, PartialEq)]
enum Pin {
    No,
    /// Süre dolunca kapanır.
    Flash,
    /// `unpin` çağrılana kadar kalır ve başka metin kabul etmez.
    Sticky,
}

/// Kısayol kaydı: `unpin` çağrılana kadar açık kalır.
pub fn pin(text: &str) {
    unpin();
    BLOCKED.set(false);
    show(text);
    PINNED.set(Pin::Sticky);
}

/// Kutunun yeri.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// İmlecin hizasında, görev çubuğunun üstünde.
    Cursor,
    /// Etkin (yoksa birincil) ekranın çalışma alanının ortası.
    Center,
}

/// Odak değişimi vb.: kısa süre görünür.
pub fn flash(text: &str) {
    flash_at(text, Place::Cursor);
}

/// Susturma kısayolu: ekranın ortasında, odağı almadan.
pub fn flash_center(text: &str) {
    flash_at(text, Place::Center);
}

fn flash_at(text: &str, place: Place) {
    unpin();
    BLOCKED.set(false);
    show_at(text, place);
    if let Some(window) = WINDOW.get() {
        PINNED.set(Pin::Flash);
        // SAFETY: pencere zamanlayıcısı; pencereyle birlikte yok olur.
        unsafe {
            SetTimer(Some(window), 1, FLASH_MS, None);
        }
    }
}

pub fn unpin() {
    if PINNED.replace(Pin::No) != Pin::No {
        conceal();
    }
}

/// Üzerine gelme kutusu açık mı? (Sabitlenen mesajlar sayılmaz.)
pub fn visible() -> bool {
    SHOWN.get() && PINNED.get() == Pin::No
}

pub fn blocked() -> bool {
    BLOCKED.get()
}

/// Sağ tık menüsü açılırken: kutuyu kapat ve imleç ayrılana kadar açma.
pub fn block() {
    BLOCKED.set(true);
    if PINNED.get() == Pin::No {
        conceal();
    }
}

/// İmleç simgeden ayrıldı.
pub fn hide() {
    BLOCKED.set(false);
    if PINNED.get() == Pin::No {
        conceal();
    }
}

/// Pencere bir kez oluşturulur; kapatmak yalnızca gizler.
fn conceal() {
    if let Some(window) = WINDOW.get() {
        SHOWN.set(false);
        // SAFETY: pencere bu iş parçacığında oluşturuldu.
        unsafe {
            let _ = KillTimer(Some(window), 1);
            let _ = ShowWindow(window, SW_HIDE);
        }
    }
}

/// Kutuyu verilen metinle gösterir; açıksa yerinde günceller.
pub fn show(text: &str) {
    show_at(text, Place::Cursor);
}

fn show_at(text: &str, place: Place) {
    if blocked() || PINNED.get() == Pin::Sticky {
        return;
    }
    let flashing = PINNED.replace(Pin::No) == Pin::Flash;
    let mut text: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: tüm GDI nesneleri bu çağrı içinde oluşturulup bırakılıyor.
    unsafe {
        let Some(window) = WINDOW.get().or_else(|| create()) else {
            return;
        };
        if flashing {
            let _ = KillTimer(Some(window), 1);
        }
        // Ölçek hedef ekrana göre olsun diye pencereyi önce oraya taşı.
        let monitor = monitor_for(place);
        if MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) != monitor {
            let area = work_area(monitor);
            let _ = SetWindowPos(
                window,
                None,
                area.left,
                area.top,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
        if render(window, &mut text, place).is_none() {
            conceal();
        } else {
            SHOWN.set(true);
        }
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
        w!("DroidTray"),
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
    WINDOW.set(Some(window));
    Some(window)
}

unsafe fn cursor() -> POINT {
    let mut point = POINT::default();
    let _ = GetCursorPos(&mut point);
    point
}

unsafe fn monitor_for(place: Place) -> HMONITOR {
    match place {
        Place::Cursor => MonitorFromPoint(cursor(), MONITOR_DEFAULTTONEAREST),
        Place::Center => MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY),
    }
}

unsafe fn work_area(monitor: HMONITOR) -> RECT {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = GetMonitorInfoW(monitor, &mut info);
    info.rcWork
}

/// Windows 11'de "Segoe UI Variable Text", yoksa "Segoe UI".
unsafe fn font(dc: HDC, dpi: i32) -> HFONT {
    let make = |face: PCWSTR| {
        CreateFontW(
            -((FONT_TENTH_POINTS * dpi + 360) / 720),
            0,
            0,
            0,
            400, // FW_NORMAL
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            face,
        )
    };
    let variable = make(w!("Segoe UI Variable Text"));
    let old = SelectObject(dc, variable.into());
    let mut face = [0u16; 32];
    GetTextFaceW(dc, Some(&mut face));
    SelectObject(dc, old);
    // GDI olmayan yazı tipi yerine sessizce başkasını seçer: adı doğrula.
    if String::from_utf16_lossy(&face).starts_with("Segoe UI Variable") {
        variable
    } else {
        let _ = DeleteObject(variable.into());
        make(w!("Segoe UI"))
    }
}

/// (x, y) pikselinin yuvarlak köşeli kutudaki gri tonu, saydamlığı ve metin
/// içeren iç bölgede olup olmadığı.
fn shade(x: i32, y: i32, width: i32, height: i32, radius: i32, border: i32) -> (u8, u8, bool) {
    let (half_w, half_h, r) = (width as f32 / 2.0, height as f32 / 2.0, radius as f32);
    let qx = (x as f32 + 0.5 - half_w).abs() - (half_w - r);
    let qy = (y as f32 + 0.5 - half_h).abs() - (half_h - r);
    // Kenara işaretli uzaklık (negatif: içeride).
    let distance = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
    let outer = (0.5 - distance).clamp(0.0, 1.0);
    let inner = (0.5 - (distance + border as f32)).clamp(0.0, 1.0);
    let mix = if outer > 0.0 { inner / outer } else { 0.0 };
    let gray = f32::from(BORDER) + (f32::from(BACKGROUND) - f32::from(BORDER)) * mix;
    (
        gray.round() as u8,
        (outer * 255.0).round() as u8,
        inner >= 1.0,
    )
}

unsafe fn render(window: HWND, text: &mut [u16], place: Place) -> Option<()> {
    let dpi = GetDpiForWindow(window).max(96) as i32;
    let scaled = |v: i32| (v * dpi + 48) / 96;

    let dc = CreateCompatibleDC(None);
    let font = font(dc, dpi);
    let old_font = SelectObject(dc, font.into());
    let mut measured = RECT::default();
    DrawTextW(
        dc,
        text,
        &mut measured,
        DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
    );
    let width = measured.right - measured.left + 2 * scaled(PADDING);
    let height = scaled(HEIGHT);

    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // üstten alta
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok();
    let result = bitmap.and_then(|bitmap| {
        let old_bitmap = SelectObject(dc, bitmap.into());
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        let gray = u32::from(BACKGROUND);
        let brush = CreateSolidBrush(COLORREF(gray * 0x01_0101));
        FillRect(dc, &rect, brush);
        let _ = DeleteObject(brush.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00FF_FFFF));
        DrawTextW(
            dc,
            text,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        let _ = GdiFlush();

        // SAFETY: DIB tam olarak width * height adet 32 bit pikseldir (BGRA).
        let pixels =
            std::slice::from_raw_parts_mut(bits.cast::<u8>(), (width * height * 4) as usize);
        for (i, pixel) in pixels.chunks_exact_mut(4).enumerate() {
            let (x, y) = (i as i32 % width, i as i32 / width);
            let (tone, alpha, interior) =
                shade(x, y, width, height, scaled(RADIUS), scaled(1).max(1));
            if interior {
                pixel[3] = 255; // metin ve zemin aynen kalır
            } else {
                // Katmanlı pencere önceden çarpılmış alfa ister.
                let value = (u16::from(tone) * u16::from(alpha) / 255) as u8;
                pixel.copy_from_slice(&[value, value, value, alpha]);
            }
        }

        let shown = present(window, dc, width, height, scaled(MARGIN), place);
        SelectObject(dc, old_bitmap);
        let _ = DeleteObject(bitmap.into());
        shown
    });
    SelectObject(dc, old_font);
    let _ = DeleteObject(font.into());
    let _ = DeleteDC(dc);
    result
}

unsafe fn present(
    window: HWND,
    dc: HDC,
    width: i32,
    height: i32,
    margin: i32,
    place: Place,
) -> Option<()> {
    let area = work_area(monitor_for(place));
    let position = match place {
        Place::Center => POINT {
            x: (area.left + area.right - width) / 2,
            y: (area.top + area.bottom - height) / 2,
        },
        Place::Cursor => {
            let cursor = cursor();
            let max_x = (area.right - width - margin).max(area.left + margin);
            let x = (cursor.x - width / 2).clamp(area.left + margin, max_x);
            let y = if cursor.y < area.top {
                area.top + margin // görev çubuğu üstte
            } else {
                (area.bottom - height - margin).min(cursor.y - height - margin - margin / 2)
            };
            POINT { x, y }
        }
    };
    let size = SIZE {
        cx: width,
        cy: height,
    };
    let origin = POINT::default();
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    UpdateLayeredWindow(
        window,
        None,
        Some(&position),
        Some(&size),
        Some(dc),
        Some(&origin),
        COLORREF(0),
        Some(&blend),
        ULW_ALPHA,
    )
    .ok()?;
    let _ = SetWindowPos(
        window,
        Some(HWND_TOPMOST),
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
    Some(())
}

unsafe extern "system" fn wndproc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_TIMER {
        unpin();
        return LRESULT(0);
    }
    DefWindowProcW(window, msg, wp, lp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_transparent_border_and_fill() {
        let at = |x, y| shade(x, y, 200, 32, 9, 1);
        assert_eq!(at(0, 0).1, 0, "köşe şeffaf");
        assert_eq!(at(100, 0), (BORDER, 255, false));
        assert_eq!(at(0, 16), (BORDER, 255, false));
        assert_eq!(at(100, 16), (BACKGROUND, 255, true));
    }
}
