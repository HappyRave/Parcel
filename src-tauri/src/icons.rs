use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;

use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HDC,
};
use windows_sys::Win32::UI::Shell::SHDefExtractIconW;
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

/// Pixels per side of an app icon: a 22 px tile at up to 200 % scale.
pub const APP_ICON_SIZE: u32 = 48;

/// The first icon in the executable at `path` as a PNG, `size` pixels square.
///
/// # Errors
/// When the file has no icon, isn't a local absolute path, or Windows fails to draw it.
pub fn exe_icon(path: &str, size: u32) -> Result<Vec<u8>, String> {
    // A UNC path would make Windows reach out over the network for the file.
    if !Path::new(path).is_absolute() || path.starts_with(r"\\") {
        return Err(format!("not a local path: {path}"));
    }
    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut icon: HICON = null_mut();
    // SAFETY: `wide` is NUL-terminated and outlives the call; only the large icon is asked for.
    let hr = unsafe { SHDefExtractIconW(wide.as_ptr(), 0, 0, &raw mut icon, null_mut(), size) };
    if hr != 0 || icon.is_null() {
        return Err(format!("no icon in {path} (0x{hr:08x})"));
    }
    let rgba = icon_rgba(icon);
    // SAFETY: `icon` came from SHDefExtractIconW and is destroyed once.
    unsafe { DestroyIcon(icon) };
    let (width, height, rgba) = rgba?;
    png(width, height, &rgba)
}

/// Draws `icon` into straight RGBA.
fn icon_rgba(icon: HICON) -> Result<(u32, u32, Vec<u8>), String> {
    // SAFETY: zeroed ICONINFO is a valid out-parameter.
    let mut info: ICONINFO = unsafe { std::mem::zeroed() };
    // SAFETY: `icon` is a live icon handle.
    if unsafe { GetIconInfo(icon, &raw mut info) } == 0 {
        return Err("GetIconInfo failed".into());
    }
    // SAFETY: a null-compatible DC is the screen's; deleted below.
    let dc = unsafe { CreateCompatibleDC(null_mut()) };
    let result = if info.hbmColor.is_null() {
        Err("monochrome icon".into())
    } else {
        draw(dc, info.hbmColor, info.hbmMask)
    };
    // SAFETY: GetIconInfo hands over both bitmaps; each handle is deleted once.
    unsafe {
        DeleteDC(dc);
        DeleteObject(info.hbmColor);
        DeleteObject(info.hbmMask);
    }
    result
}

fn draw(dc: HDC, color: HBITMAP, mask: HBITMAP) -> Result<(u32, u32, Vec<u8>), String> {
    // SAFETY: zeroed BITMAP is a valid out-parameter of its own size.
    let mut bm: BITMAP = unsafe { std::mem::zeroed() };
    let got = unsafe { GetObjectW(color, size_of::<BITMAP>() as i32, (&raw mut bm).cast()) };
    if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
        return Err("can't read the icon bitmap".into());
    }
    let (width, height) = (bm.bmWidth.unsigned_abs(), bm.bmHeight.unsigned_abs());
    let mut bgra = bits(dc, color, width, height)?;
    // Old icons carry no alpha: the mask says which pixels show.
    if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        let mask = bits(dc, mask, width, height)?;
        for (p, m) in bgra
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(mask.as_chunks::<4>().0)
        {
            p[3] = if m[0] == 0 { 255 } else { 0 };
        }
    }
    for p in bgra.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    Ok((width, height, bgra))
}

/// The top `height` rows of `bitmap` as 32-bit BGRA, top-down.
fn bits(dc: HDC, bitmap: HBITMAP, width: u32, height: u32) -> Result<Vec<u8>, String> {
    // SAFETY: zeroed BITMAPINFO is valid; the header fields that matter are set below.
    let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: -(height as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..bmi.bmiHeader
    };
    let mut out = vec![0u8; (width * height * 4) as usize];
    // SAFETY: `out` holds exactly `height` rows of `width` 32-bit pixels.
    let rows = unsafe {
        GetDIBits(
            dc,
            bitmap,
            0,
            height,
            out.as_mut_ptr().cast(),
            &raw mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if rows != height as i32 {
        return Err("GetDIBits failed".into());
    }
    Ok(out)
}

fn png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notepad_has_an_icon() {
        let png_bytes = exe_icon(r"C:\Windows\System32\notepad.exe", APP_ICON_SIZE).unwrap();
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut buf).unwrap();
        assert_eq!((frame.width, frame.height), (APP_ICON_SIZE, APP_ICON_SIZE));
        let alpha: Vec<u8> = buf.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
        assert!(alpha.contains(&0), "transparent corners");
        assert!(alpha.contains(&255), "an opaque body");
    }

    #[test]
    fn files_without_icons_fail() {
        let path = std::env::temp_dir().join(format!("parcel-no-icon-{}.exe", std::process::id()));
        std::fs::write(&path, b"not an executable").unwrap();
        let result = exe_icon(path.to_str().unwrap(), APP_ICON_SIZE);
        std::fs::remove_file(&path).unwrap();
        assert!(result.is_err());
    }

    #[test]
    fn network_and_relative_paths_are_refused() {
        assert!(exe_icon(r"\\server\share\app.exe", APP_ICON_SIZE).is_err());
        assert!(exe_icon(r"app.exe", APP_ICON_SIZE).is_err());
    }
}
