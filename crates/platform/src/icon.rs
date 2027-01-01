//! The picture Explorer shows for a program or file.

use std::{ffi::c_void, mem::size_of};

use ::windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::{
            BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
            DeleteObject, GetDIBits, GetObjectW, HBITMAP,
        },
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
        UI::Shell::{
            IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK,
            SIIGBF_ICONONLY,
        },
    },
    core::HSTRING,
};

/// Width, height and RGBA pixels, or `None` when `path` names no file.
pub fn file_icon(path: &str) -> Option<(u32, u32, Vec<u8>)> {
    // SAFETY: COM is set up for this thread first; the bitmap is ours to delete.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let size = SIZE { cx: 128, cy: 128 };
        let bitmap = item.GetImage(size, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let pixels = pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        pixels
    }
}

/// # Safety
/// `bitmap` must be a bitmap that exists.
unsafe fn pixels(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut facts = BITMAP::default();
    // SAFETY: the buffer is a BITMAP and its size is given.
    let read = unsafe {
        GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut facts).cast::<c_void>()),
        )
    };
    let (width, height) = (facts.bmWidth, facts.bmHeight);
    if read == 0 || !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative for rows from the top.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut data = vec![0u8; (width * height * 4) as usize];
    // SAFETY: `data` holds the rows that `info` describes.
    let rows = unsafe {
        let screen = CreateCompatibleDC(None);
        let rows = GetDIBits(
            screen,
            bitmap,
            0,
            height as u32,
            Some(data.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(screen);
        rows
    };
    (rows == height).then(|| {
        straighten(&mut data);
        (width as u32, height as u32, data)
    })
}

/// Windows gives blue first, with the colours already multiplied by the opacity.
fn straighten(data: &mut [u8]) {
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        let alpha = u16::from(pixel[3]);
        for c in &mut pixel[..3] {
            *c = (u16::from(*c) * 255).checked_div(alpha).map_or(*c, |v| v.min(255) as u8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_icon_of_a_program() {
        let path = format!("{}\\explorer.exe", std::env::var("WINDIR").unwrap());
        let (width, height, data) = file_icon(&path).unwrap();
        assert_eq!(data.len(), (width * height * 4) as usize);
        assert!(data.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        assert!(file_icon("no-such-file").is_none());
    }
}
