//! Windows panosunda Unicode metin okuma ve yazma.

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};

const CF_UNICODETEXT: u32 = 13;

/// Pano başka bir uygulamada açıksa birkaç kez dener; kapatmayı garanti eder.
fn with_clipboard<R>(owner: HWND, f: impl FnOnce() -> Option<R>) -> Option<R> {
    for attempt in 0..5 {
        // SAFETY: açılan pano aşağıda kapatılır.
        if unsafe { OpenClipboard(Some(owner)) }.is_ok() {
            let result = f();
            // SAFETY: panoyu biz açtık.
            unsafe {
                let _ = CloseClipboard();
            }
            return result;
        }
        if attempt < 4 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    None
}

pub fn read(owner: HWND) -> Option<String> {
    with_clipboard(owner, || {
        // SAFETY: tanıtıcı panoya aittir; kilitliyken boyutu aşılmadan okunur.
        unsafe {
            let memory = HGLOBAL(GetClipboardData(CF_UNICODETEXT).ok()?.0);
            let length = GlobalSize(memory) / 2;
            let pointer = GlobalLock(memory).cast::<u16>();
            if pointer.is_null() {
                return None;
            }
            let units = std::slice::from_raw_parts(pointer, length);
            let end = units.iter().position(|&u| u == 0).unwrap_or(length);
            let text = String::from_utf16_lossy(&units[..end]);
            let _ = GlobalUnlock(memory);
            Some(text)
        }
    })
}

/// `owner` bu uygulamanın penceresi olmalı; yoksa SetClipboardData başarısız olur.
pub fn write(owner: HWND, text: &str) {
    // Android satır sonu "\n"; Windows uygulamaları "\r\n" bekler.
    let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    with_clipboard(owner, || {
        // SAFETY: bellek tam boyutta ayrılır; SetClipboardData başarılıysa
        // sahiplik sisteme geçer, değilse biz bırakırız.
        unsafe {
            EmptyClipboard().ok()?;
            let memory = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2).ok()?;
            let pointer = GlobalLock(memory).cast::<u16>();
            if pointer.is_null() {
                let _ = GlobalFree(Some(memory));
                return None;
            }
            std::ptr::copy_nonoverlapping(units.as_ptr(), pointer, units.len());
            let _ = GlobalUnlock(memory);
            if SetClipboardData(CF_UNICODETEXT, Some(HANDLE(memory.0))).is_err() {
                let _ = GlobalFree(Some(memory));
            }
            Some(())
        }
    });
}
