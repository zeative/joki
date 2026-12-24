//! Pictures that Windows itself hands out, such as icons.

use base64::Engine;
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    DIB_RGB_COLORS, HBITMAP,
};

/// The head of a picture with four bytes per pixel, blue first, whose top row comes first.
pub fn head(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            // Upside down is the usual way, and a minus says that it is not.
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// The pixels, four bytes each with blue first, and their size. The bitmap is given back to Windows.
pub fn pixels(bitmap: HBITMAP) -> Option<(Vec<u8>, i32, i32)> {
    let mut about = BITMAP::default();
    let to = (&raw mut about).cast();
    let known = unsafe { GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(to)) } != 0;
    let (w, h) = (about.bmWidth, about.bmHeight.abs());
    let mut px = vec![0u8; if known { (w * h * 4) as usize } else { 0 }];
    let mut head = head(w, h);
    let lines = unsafe {
        let screen = GetDC(None);
        let to = Some(px.as_mut_ptr().cast());
        let lines = match known {
            true => GetDIBits(screen, bitmap, 0, h as u32, to, &mut head, DIB_RGB_COLORS),
            false => 0,
        };
        ReleaseDC(None, screen);
        let _ = DeleteObject(bitmap.into());
        lines
    };
    (lines == h && h > 0).then_some((px, w, h))
}

/// As a PNG in a data URL.
pub fn png(bitmap: HBITMAP) -> Option<String> {
    let (mut px, w, h) = pixels(bitmap)?;
    // Icons without any see-through part leave that byte empty.
    let solid = px.chunks_exact(4).all(|p| p[3] == 0);
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        match p[3] {
            _ if solid => p[3] = 255,
            0 | 255 => {}
            // The colours come already mixed with how see-through they are.
            a => p[..3]
                .iter_mut()
                .for_each(|c| *c = (u32::from(*c) * 255 / u32::from(a)).min(255) as u8),
        }
    }
    let mut out = vec![];
    let mut encoder = png::Encoder::new(&mut out, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().ok()?.write_image_data(&px).ok()?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(out);
    Some(format!("data:image/png;base64,{b64}"))
}
