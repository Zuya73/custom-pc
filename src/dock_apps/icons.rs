use super::*;
pub(super) fn render_icon(icon: HICON) -> Option<Pixmap> {
    if icon.is_null() {
        return None;
    }
    unsafe {
        let mut info: BITMAPINFO = mem::zeroed();
        let h = &mut info.bmiHeader;
        h.biSize = mem::size_of::<BITMAPINFOHEADER>() as u32;
        h.biWidth = 32;
        h.biHeight = -32;
        h.biPlanes = 1;
        h.biBitCount = 32;
        let mut bits = null_mut();
        let bmp = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            DeleteObject(bmp);
            return None;
        }
        let old = SelectObject(dc, bmp);
        // Composite over black and white to recover alpha even for masked legacy icons.
        let draw = |bg: u8| {
            let mut px = [0u8; 32 * 32 * 4];
            std::ptr::write_bytes(bits.cast::<u8>(), bg, px.len());
            if DrawIconEx(dc, 0, 0, icon, 32, 32, 0, null_mut(), DI_NORMAL) == 0 {
                return None;
            }
            GdiFlush();
            std::ptr::copy_nonoverlapping(bits.cast::<u8>(), px.as_mut_ptr(), px.len());
            Some(px)
        };
        let black = draw(0);
        let white = draw(255);
        SelectObject(dc, old);
        DeleteDC(dc);
        DeleteObject(bmp);
        let mut out = Pixmap::new(32, 32)?;
        for ((dst, b), w) in out
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(black?.as_chunks::<4>().0.iter())
            .zip(white?.as_chunks::<4>().0.iter())
        {
            let a = (255 - w[0].saturating_sub(b[0]))
                .max(b[0])
                .max(b[1])
                .max(b[2]);
            dst.copy_from_slice(&[b[2], b[1], b[0], a]);
        }
        Some(out)
    }
}
pub fn file_icon(path: &Path) -> Option<Pixmap> {
    unsafe {
        let mut info: SHFILEINFOW = mem::zeroed();
        let list = SHGetFileInfoW(
            wide_path(path).as_ptr(),
            0,
            &mut info,
            mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX,
        );
        if list == 0 {
            return None;
        }
        let icon = ImageList_GetIcon(list as isize, info.iIcon, ILD_TRANSPARENT);
        let image = render_icon(icon);
        DestroyIcon(icon);
        image
    }
}
pub(crate) fn window_icon(hwnd: HWND) -> Option<Pixmap> {
    unsafe {
        let mut icon = 0;
        SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            ICON_BIG as usize,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            35,
            &mut icon,
        );
        if icon == 0 {
            icon = GetClassLongPtrW(hwnd, GCLP_HICON)
        }
        if icon == 0 {
            icon = GetClassLongPtrW(hwnd, GCLP_HICONSM)
        }
        // WM_GETICON and class icons are borrowed.
        render_icon(icon as HICON)
    }
}
