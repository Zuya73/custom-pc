//! Windows clipboard and exchange-rate provider for the portable calculator.
mod rates;
pub(super) use neon_core::launcher::calc::Answer;
#[derive(Default)]
pub struct Tool(rates::Bank);
impl Tool {
    pub fn tick(&mut self) -> bool {
        self.0.tick()
    }
    pub fn eval(&mut self, query: &str) -> Option<Answer> {
        neon_core::launcher::calc::eval(query, |n, from, to| self.0.convert(n, from, to))
    }
}
pub fn copy(value: &str, owner: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::{DataExchange::*, Memory::*},
    };
    let data = crate::layer::wide(value);
    unsafe {
        if owner.is_null() {
            return false;
        }
        let h = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
        if h.is_null() {
            return false;
        }
        let p = GlobalLock(h);
        if p.is_null() {
            GlobalFree(h);
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p.cast(), data.len());
        GlobalUnlock(h);
        if OpenClipboard(owner) == 0 {
            GlobalFree(h);
            return false;
        }
        let ok = EmptyClipboard() != 0 && !SetClipboardData(13, h).is_null();
        CloseClipboard();
        if !ok {
            GlobalFree(h);
        }
        ok
    }
}
