//! Klavye & Fare: düşük seviyeli kancalar ve odak geçişi.
//!
//! Klavye kancası yalnızca Klavye & Fare açıkken, susturma kısayolu seçiliyken
//! ya da kısayol kaydedilirken vardır. Fare kancası ve imleci gizleyen pencere
//! sadece odak Android'deyken vardır. Her şey ana iş parçacığında çalışır;
//! kancalar asla beklemez.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx,
};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT,
    RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, ClipCursor, CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos,
    GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, RegisterClassW, SetCursor,
    SetCursorPos, SetLayeredWindowAttributes, SetWindowsHookExW, ShowWindow, UnhookWindowsHookEx,
    HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_UP, LWA_ALPHA, MSLLHOOKSTRUCT, SM_CXSCREEN,
    SM_CYSCREEN, SW_SHOWNOACTIVATE, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_INPUT, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::control::Msg;
use crate::controller::Shared;
use crate::hid;
use crate::keys::{Effect, Key, Router, Shortcut};
use crate::mouse::{screen_ratio, Scaler, Sensitivity};
use crate::profile::InputKind;
use crate::sdk;
use crate::usb_watcher::Waker;

const CURSOR_CLASS: PCWSTR = w!("DroidTrayCapture");
/// İmleci örten görünmez karenin kenarı.
const COVER: i32 = 64;

pub enum Notice {
    Recorded(Shortcut),
    RecordCancelled,
    Mute,
    Paste,
}

#[derive(Default)]
struct State {
    router: Router,
    shared: Option<Arc<Shared>>,
    waker: Option<Waker>,
    notices: Vec<Notice>,
    /// Android tarafındaki aygıtlar güncel odağa göre kuruldu.
    devices: bool,
    /// Oluşturulan UHID aygıtları.
    created: Vec<u16>,
    /// SDK modunda Android'de basılı tuşlar: (Windows kodu, Android kodu).
    sdk_down: Vec<(u8, u32)>,
    buttons: u8,
    wheel: i32,
    pan: i32,
    /// Ham girişte çarpan; None = Otomatik (kancadaki fark kullanılır).
    raw: Option<f32>,
    /// Otomatik moddaki ekran oranı.
    ratio: f32,
    scaler: Scaler,
    /// Ham modda imlecin kilitlendiği nokta.
    anchor: POINT,
    /// Mutlak konum bildiren aygıtlar (uzak masaüstü, tablet) için son nokta.
    absolute: Option<(i32, i32)>,
}

impl State {
    fn send(&self, message: Msg) {
        if let Some(shared) = &self.shared {
            shared.send_control(message);
        }
    }

    /// Ölçeklenmiş hareketi biriktiriciye ekler.
    fn motion(&mut self, dx: i32, dy: i32) {
        let factor = self.raw.unwrap_or(self.ratio);
        let (x, y) = self.scaler.apply(dx, dy, factor);
        if x != 0 || y != 0 {
            if let Some(shared) = &self.shared {
                shared.move_mouse(x, y);
            }
        }
    }

    /// Android tarafındaki aygıtları yönlendiricinin durumuna uydurur.
    fn sync_devices(&mut self) {
        let want = self.router.android();
        if want == self.devices {
            return;
        }
        self.devices = want;
        self.buttons = 0;
        (self.wheel, self.pan) = (0, 0);
        if let Some(shared) = &self.shared {
            shared.take_motion();
        }
        if want {
            let Some(shared) = self.shared.clone() else {
                return;
            };
            if shared.input_kind() == Some(InputKind::Uhid) {
                self.created.push(hid::KEYBOARD);
            }
            if shared.mouse_ok() {
                self.created.push(hid::MOUSE);
            }
            for &id in &self.created {
                shared.send_control(Msg::Raw(hid::create(id)));
            }
        } else {
            // Aygıtı kaldırmak basılı her şeyi de bırakır.
            for id in std::mem::take(&mut self.created) {
                self.send(Msg::Raw(hid::destroy(id)));
            }
            for (_, code) in std::mem::take(&mut self.sdk_down) {
                self.send(Msg::Raw(sdk::keycode(true, code, 0)));
            }
        }
    }

    fn kind(&self) -> Option<InputKind> {
        self.shared.as_ref().and_then(|s| s.input_kind())
    }

    /// Android'e ait bir tuş olayı: UHID raporu ya da SDK enjeksiyonu.
    fn forward(&mut self, key: Key) {
        match self.kind() {
            Some(InputKind::Uhid) => self.send(Msg::Raw(self.router.report())),
            Some(InputKind::Sdk) => self.inject(key),
            None => {}
        }
    }

    /// Yazdırılabilir tuşlar Windows düzenine göre metin, gerisi tuş kodu.
    fn inject(&mut self, key: Key) {
        let mods = self.router.mods();
        // AltGr: sahte sol Ctrl yönlendiriciye girmediği için yalnız sağ Alt görünür.
        let altgr = self.router.android_holds(0xA5);
        let mut meta = 0;
        for (on, bit) in [
            (mods.shift, sdk::META_SHIFT),
            (mods.ctrl, sdk::META_CTRL),
            (mods.alt && !altgr, sdk::META_ALT),
            (mods.win, sdk::META_META),
        ] {
            if on {
                meta |= bit;
            }
        }
        if key.up {
            if let Some(i) = self.sdk_down.iter().position(|&(vk, _)| vk == key.vk) {
                let (_, code) = self.sdk_down.remove(i);
                self.send(Msg::Raw(sdk::keycode(true, code, meta)));
            }
            return;
        }
        let shortcut = mods.ctrl || mods.win || (mods.alt && !altgr);
        if !shortcut && key.vk != 0x20 {
            if let Some(text) = typed(key, mods.shift, altgr) {
                self.send(Msg::Raw(sdk::text(&text)));
                return;
            }
        }
        if let Some(code) = sdk::android_key(key.vk, key.extended) {
            if !self.sdk_down.iter().any(|&(vk, _)| vk == key.vk) {
                self.sdk_down.push((key.vk, code));
            }
            self.send(Msg::Raw(sdk::keycode(false, code, meta)));
        }
    }
}

/// Tuşun etkin Windows klavye düzeninde yazdığı metin.
fn typed(key: Key, shift: bool, altgr: bool) -> Option<String> {
    let mut state = [0u8; 256];
    if shift {
        state[0x10] = 0x80;
    }
    if altgr {
        for vk in [0x11, 0x12, 0xA2, 0xA5] {
            state[vk] = 0x80;
        }
    }
    let mut buffer = [0u16; 8];
    // SAFETY: tamponlar geçerli. Bayrak 4: klavye durumu (ölü tuş) değişmez.
    let length = unsafe {
        state[0x14] = (GetKeyState(0x14) & 1) as u8;
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
        ToUnicodeEx(
            u32::from(key.vk),
            u32::from(key.scan),
            &state,
            &mut buffer,
            4,
            Some(layout),
        )
    };
    // Negatif: ölü tuş; aralıklı biçimi tamponda.
    let length = (length.unsigned_abs() as usize).min(buffer.len());
    let text = String::from_utf16_lossy(&buffer[..length]);
    (!text.is_empty() && !text.chars().any(char::is_control)).then_some(text)
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    static KEYBOARD: Cell<Option<HHOOK>> = const { Cell::new(None) };
    static CAPTURE: Cell<Option<(HHOOK, HWND)>> = const { Cell::new(None) };
    static FOCUSED: Cell<bool> = const { Cell::new(false) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok().map(|mut s| f(&mut s)))
}

/// Ayarlara göre klavye kancasını kurar ya da kaldırır. Kanca geri
/// çağrımının içinden çağrılmamalıdır.
pub fn configure(shared: &Arc<Shared>, waker: Waker) {
    let keyboard_mouse = shared.keyboard_mouse();
    let focus = keyboard_mouse
        .then(|| Shortcut::parse(&shared.shortcut()))
        .flatten();
    let mute = shared
        .audio_stream()
        .then(|| Shortcut::parse(&shared.mute_shortcut()))
        .flatten();
    if !keyboard_mouse {
        release();
    }
    let recording = with(|s| {
        s.shared = Some(Arc::clone(shared));
        s.waker = Some(waker);
        s.router.shortcut = focus;
        s.router.mute = mute;
        s.router.paste = shared.clipboard_sync();
        if !keyboard_mouse {
            s.router.can_switch = false;
        }
        s.router.recording
    })
    .unwrap_or(false);

    if keyboard_mouse || mute.is_some() || recording {
        if KEYBOARD.get().is_some() {
            return;
        }
        with(|s| s.router.reset());
        // SAFETY: geri çağırım bu modülde; ileti döngüsü olan iş parçacığında.
        unsafe {
            let module = GetModuleHandleW(None).ok().map(Into::into);
            KEYBOARD.set(SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), module, 0).ok());
        }
    } else {
        remove_keyboard_hook();
    }
}

fn remove_keyboard_hook() {
    if let Some(hook) = KEYBOARD.take() {
        // SAFETY: tanıtıcı SetWindowsHookExW'den geldi.
        unsafe {
            let _ = UnhookWindowsHookEx(hook);
        }
    }
}

/// Çıkış: odak Windows'a, tüm kancalar kaldırılır.
pub fn disable() {
    release();
    remove_keyboard_hook();
    with(|s| *s = State::default());
}

/// Sıradaki tuş kısayol olarak kaydedilir; ardından `configure` çağrılmalı.
pub fn start_recording() {
    with(|s| s.router.recording = true);
}

/// Giriş kutusu açıkken kısayollar devre dışı.
pub fn set_suspended(on: bool) {
    with(|s| s.router.suspended = on);
}

/// Bağlantı durumu; koparsa odak Windows'a döner (imleci `sync` bırakır).
pub fn set_connected(connected: bool) {
    with(|s| {
        // Ne klavye ne fare gönderilebiliyorsa odak değiştirilmez.
        let connected = connected
            && s.shared
                .as_ref()
                .is_some_and(|sh| sh.input_kind().is_some() || sh.mouse_ok());
        s.router.can_switch = connected;
        if !connected {
            s.router.focus_windows();
            s.sync_devices();
        }
    });
}

pub fn release() {
    with(|s| {
        s.router.focus_windows();
        s.sync_devices();
    });
    stop_capture();
    FOCUSED.set(false);
}

pub fn take_notices() -> Vec<Notice> {
    with(|s| std::mem::take(&mut s.notices)).unwrap_or_default()
}

/// Ana döngü çağırır: imleç yakalamayı odağa uydurur. Odak değiştiyse yeni
/// durumu (true = Android) döndürür.
pub fn sync() -> Option<bool> {
    let android = with(|s| s.router.android()).unwrap_or(false);
    if android == FOCUSED.get() {
        return None;
    }
    if android {
        // Fare gönderilemiyorsa yalnızca klavye Android'e geçer.
        let mouse = with(|s| s.shared.as_ref().is_some_and(|sh| sh.mouse_ok()));
        if mouse == Some(true) && !start_capture() {
            release();
            return None;
        }
    } else {
        stop_capture();
    }
    FOCUSED.set(android);
    Some(android)
}

fn start_capture() -> bool {
    let shared = with(|s| s.shared.clone()).flatten();
    let Some(shared) = shared else {
        return false;
    };
    let sensitivity = Sensitivity::from_key(&shared.sensitivity());
    // SAFETY: pencere ve kanca bu iş parçacığında oluşturulup bırakılır.
    unsafe {
        let Ok(instance) = GetModuleHandleW(None) else {
            return false;
        };
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(cover_proc),
            hInstance: instance.into(),
            lpszClassName: CURSOR_CLASS,
            ..Default::default()
        });
        let x = GetSystemMetrics(SM_CXSCREEN) / 2;
        let y = GetSystemMetrics(SM_CYSCREEN) / 2;
        // İmlecin altındaki neredeyse saydam pencere onu gizler. Süreç çökse
        // bile pencereyle birlikte gider; sistem imleçleri değiştirilmez.
        let Ok(window) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            CURSOR_CLASS,
            w!("DroidTray"),
            WS_POPUP,
            x - COVER / 2,
            y - COVER / 2,
            COVER,
            COVER,
            None,
            None,
            Some(instance.into()),
            None,
        ) else {
            return false;
        };
        let _ = SetLayeredWindowAttributes(window, Default::default(), 1, LWA_ALPHA);
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        // Hareket iletisi üretsin ki WM_SETCURSOR gelsin.
        let _ = SetCursorPos(x + 1, y);
        let _ = SetCursorPos(x, y);

        let mut raw = match sensitivity {
            Sensitivity::Auto => None,
            Sensitivity::Raw => Some(1.0),
            Sensitivity::Custom(factor) => Some(factor),
        };
        // Ham giriş kaydedilemezse Otomatik yola dönülür.
        if raw.is_some() && !register_raw(RIDEV_INPUTSINK, window) {
            raw = None;
        }
        let monitor = (x as u32 * 2, y as u32 * 2);
        with(|s| {
            s.raw = raw;
            s.ratio = screen_ratio(shared.phone_screen(), monitor);
            s.scaler = Scaler::default();
            s.anchor = POINT { x, y };
            s.absolute = None;
        });
        if raw.is_some() {
            clip(POINT { x, y });
        }

        match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), Some(instance.into()), 0) {
            Ok(hook) => {
                CAPTURE.set(Some((hook, window)));
                true
            }
            Err(_) => {
                release_raw();
                let _ = DestroyWindow(window);
                false
            }
        }
    }
}

fn stop_capture() {
    if let Some((hook, window)) = CAPTURE.take() {
        // SAFETY: ikisi de start_capture'da bu iş parçacığında oluşturuldu.
        unsafe {
            release_raw();
            let _ = UnhookWindowsHookEx(hook);
            let _ = DestroyWindow(window);
        }
    }
}

/// İmleci 1x1 piksele kilitler; süreç kapanırsa Windows kilidi kaldırır.
unsafe fn clip(at: POINT) {
    let rect = RECT {
        left: at.x,
        top: at.y,
        right: at.x + 1,
        bottom: at.y + 1,
    };
    let _ = ClipCursor(Some(&rect));
}

/// Genel masaüstü / fare sayfası.
unsafe fn register_raw(
    flags: windows::Win32::UI::Input::RAWINPUTDEVICE_FLAGS,
    window: HWND,
) -> bool {
    let device = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: flags,
        hwndTarget: window,
    };
    RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32).is_ok()
}

unsafe fn release_raw() {
    if with(|s| s.raw.take()).flatten().is_some() {
        // RIDEV_REMOVE boş pencere tanıtıcısı ister.
        register_raw(RIDEV_REMOVE, HWND::default());
        let _ = ClipCursor(None);
    }
}

unsafe fn raw_motion(input: HRAWINPUT) {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let read = GetRawInputData(
        input,
        RID_INPUT,
        Some(std::ptr::from_mut(&mut raw).cast()),
        &mut size,
        size_of::<RAWINPUTHEADER>() as u32,
    );
    if read == u32::MAX || raw.header.dwType != 0 {
        return; // yalnızca fare (RIM_TYPEMOUSE)
    }
    let mouse = raw.data.mouse;
    let (x, y) = (mouse.lLastX, mouse.lLastY);
    with(|s| {
        if s.raw.is_none() || !s.router.android() {
            return;
        }
        if mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 == 0 {
            s.motion(x, y);
            return;
        }
        // 0..65535 aralığını yaklaşık piksele çevir.
        let at = (
            (i64::from(x) * i64::from(s.anchor.x) * 2 / 65_535) as i32,
            (i64::from(y) * i64::from(s.anchor.y) * 2 / 65_535) as i32,
        );
        if let Some(last) = s.absolute.replace(at) {
            s.motion(at.0 - last.0, at.1 - last.1);
        }
    });
}

unsafe extern "system" fn cover_proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_SETCURSOR {
        SetCursor(None);
        return LRESULT(1);
    }
    if msg == WM_INPUT {
        raw_motion(HRAWINPUT(lp.0 as *mut _));
    }
    DefWindowProcW(window, msg, wp, lp)
}

unsafe extern "system" fn keyboard_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: WH_KEYBOARD_LL için lp geçerli bir KBDLLHOOKSTRUCT'tır.
        let data = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let key = Key {
            vk: data.vkCode as u8,
            scan: data.scanCode as u16,
            extended: data.flags.0 & LLKHF_EXTENDED.0 != 0,
            up: data.flags.0 & LLKHF_UP.0 != 0,
        };
        let swallow = with(|s| {
            if !s.router.android() {
                s.router
                    .prune(key.vk, |vk| GetAsyncKeyState(i32::from(vk)) < 0);
            }
            let (swallow, effect) = s.router.key(key);
            let wake = !matches!(effect, Effect::None | Effect::Report);
            // SDK enjeksiyonunda tuş tekrarını Android üretmez.
            if effect == Effect::None
                && swallow
                && !key.up
                && s.router.android_holds(key.vk)
                && s.kind() == Some(InputKind::Sdk)
            {
                s.inject(key);
            }
            match effect {
                Effect::Report => s.forward(key),
                Effect::ToAndroid | Effect::ToWindows => s.sync_devices(),
                Effect::Recorded(shortcut) => s.notices.push(Notice::Recorded(shortcut)),
                Effect::RecordCancelled => s.notices.push(Notice::RecordCancelled),
                Effect::Mute => s.notices.push(Notice::Mute),
                Effect::Paste => s.notices.push(Notice::Paste),
                Effect::None => {}
            }
            if wake {
                if let Some(waker) = s.waker {
                    waker.wake();
                }
            }
            swallow
        });
        if swallow == Some(true) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

unsafe extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: WH_MOUSE_LL için lp geçerli bir MSLLHOOKSTRUCT'tır.
        let data = &*(lp.0 as *const MSLLHOOKSTRUCT);
        let high = (data.mouseData >> 16) as u16;
        let swallow = with(|s| {
            if !s.router.android() {
                return false;
            }
            let side = if high == 1 { 8 } else { 16 };
            let message = wp.0 as u32;
            let (press, lift) = match message {
                WM_LBUTTONDOWN => (1, 0),
                WM_LBUTTONUP => (0, 1),
                WM_RBUTTONDOWN => (2, 0),
                WM_RBUTTONUP => (0, 2),
                WM_MBUTTONDOWN => (4, 0),
                WM_MBUTTONUP => (0, 4),
                WM_XBUTTONDOWN => (side, 0),
                WM_XBUTTONUP => (0, side),
                _ => (0, 0),
            };
            // Windows'ta basılan bir tuşun bırakılması Windows'a gitsin.
            if lift != 0 && s.buttons & lift == 0 {
                return false;
            }
            s.buttons = (s.buttons | press) & !lift;

            let (mut wheel, mut pan) = (0, 0);
            match message {
                WM_MOUSEMOVE => {
                    if s.raw.is_some() {
                        // Hareket ham girişten gelir. Olayı yutmak onu da keser;
                        // imleç zaten kilitli. Kilit kalktıysa yenile.
                        if data.pt.x != s.anchor.x || data.pt.y != s.anchor.y {
                            clip(s.anchor);
                        }
                        return false;
                    }
                    // Olay yutulduğu için imleç yerinde kalır: fark = hareket.
                    // Fark, Windows'un hız ve ivme ayarını zaten içerir.
                    let mut at = POINT::default();
                    if GetCursorPos(&mut at).is_ok() {
                        s.motion(data.pt.x - at.x, data.pt.y - at.y);
                    }
                    return true;
                }
                WM_MOUSEWHEEL => {
                    s.wheel += i32::from(high as i16);
                    wheel = s.wheel / 120;
                    s.wheel %= 120;
                }
                WM_MOUSEHWHEEL => {
                    s.pan += i32::from(high as i16);
                    pan = s.pan / 120;
                    s.pan %= 120;
                }
                _ => {}
            }
            let (dx, dy) = s.shared.as_ref().map_or((0, 0), |sh| sh.take_motion());
            s.send(Msg::Mouse {
                buttons: s.buttons,
                dx,
                dy,
                wheel,
                pan,
            });
            true
        });
        if swallow == Some(true) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wp, lp)
}
