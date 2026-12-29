//! Gizli pencere ile WM_DEVICECHANGE dinleme ve Win32 ileti döngüsü.

use std::sync::mpsc::Sender;
use std::sync::OnceLock;

use anyhow::Result;
use windows::core::w;
use windows::Win32::Devices::Usb::GUID_DEVINTERFACE_USB_DEVICE;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW,
    RegisterClassW, RegisterDeviceNotificationW, TranslateMessage, UnregisterDeviceNotification,
    DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DBT_DEVTYP_DEVICEINTERFACE,
    DEVICE_NOTIFY_WINDOW_HANDLE, DEV_BROADCAST_DEVICEINTERFACE_W, HDEVNOTIFY, MSG, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_APP, WM_DEVICECHANGE, WM_MENUSELECT, WNDCLASSW,
};

use crate::controller::Event;

static EVENTS: OnceLock<Sender<Event>> = OnceLock::new();

pub struct UsbWatcher {
    window: HWND,
    notification: HDEVNOTIFY,
}

/// Başka iş parçacığından ileti döngüsünü uyandırır.
#[derive(Clone, Copy)]
pub struct Waker(isize);

impl Waker {
    pub fn wake(self) {
        // SAFETY: PostMessageW iş parçacığı güvenlidir; pencere yoksa hata döner.
        unsafe {
            let _ = PostMessageW(Some(HWND(self.0 as *mut _)), WM_APP, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn wndproc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_MENUSELECT {
        crate::menu::on_select(wp, lp);
    }
    if msg == WM_DEVICECHANGE {
        let kind = wp.0 as u32;
        if kind == DBT_DEVICEARRIVAL || kind == DBT_DEVICEREMOVECOMPLETE {
            if let Some(tx) = EVENTS.get() {
                let _ = tx.send(Event::UsbChanged);
            }
        }
    }
    DefWindowProcW(window, msg, wp, lp)
}

impl UsbWatcher {
    pub fn new(events: Sender<Event>) -> Result<Self> {
        let _ = EVENTS.set(events);
        // SAFETY: sınıf ve pencere aynı modülde, yapılar çağrı süresince geçerli.
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = w!("DroidTrayUsbWatcher");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                lpszClassName: class,
                ..Default::default()
            });
            // Hiç gösterilmeyen pencere.
            let window = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                class,
                w!("DroidTray"),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )?;

            let filter = DEV_BROADCAST_DEVICEINTERFACE_W {
                dbcc_size: size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32,
                dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE.0,
                dbcc_classguid: GUID_DEVINTERFACE_USB_DEVICE,
                ..Default::default()
            };
            let notification = RegisterDeviceNotificationW(
                HANDLE(window.0),
                std::ptr::from_ref(&filter).cast(),
                DEVICE_NOTIFY_WINDOW_HANDLE,
            )?;
            Ok(Self {
                window,
                notification,
            })
        }
    }

    /// Pano sahibi olarak kullanılan gizli pencere.
    pub fn window(&self) -> HWND {
        self.window
    }

    pub fn waker(&self) -> Waker {
        Waker(self.window.0 as isize)
    }
}

impl Drop for UsbWatcher {
    fn drop(&mut self) {
        // SAFETY: her ikisi de new() içinde bu iş parçacığında oluşturuldu.
        unsafe {
            let _ = UnregisterDeviceNotification(self.notification);
            let _ = DestroyWindow(self.window);
        }
    }
}

/// `tick` false döndürene kadar iletileri işler. Boştayken CPU harcamaz.
pub fn run_message_loop(mut tick: impl FnMut() -> bool) {
    let mut msg = MSG::default();
    // SAFETY: standart Win32 ileti döngüsü.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if !tick() {
                break;
            }
        }
    }
}
