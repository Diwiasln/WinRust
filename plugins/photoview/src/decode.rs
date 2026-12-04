// Decodes any picture Windows has a codec for into top-down opaque BGRA, rotated by its EXIF orientation,
// transparent pixels composited over `bg` (BGR).
use windows::{
    Win32::{Foundation::GENERIC_READ, Graphics::Imaging::*, System::Com::*},
    core::*,
};

pub struct Img {
    pub w: i32,
    pub h: i32,
    pub bgra: Vec<u8>,
    /// An animated GIF: every frame as a full picture (same format as `bgra`) with how long it stays, in ms. Empty otherwise.
    pub frames: Vec<(Vec<u8>, u32)>,
    pub cur: usize,
}

impl Img {
    /// The pixels to draw now: the current frame of an animation, else the picture.
    pub fn px(&self) -> &[u8] {
        self.frames.get(self.cur).map_or(&self.bgra, |f| &f.0)
    }
    /// Moves to the next frame; the time it stays (ms), or None for a still picture.
    pub fn advance(&mut self) -> Option<u32> {
        if self.frames.len() < 2 {
            return None;
        }
        self.cur = (self.cur + 1) % self.frames.len();
        Some(self.frames[self.cur].1)
    }
}

/// Transparent pixels (premultiplied) over `bg` -> opaque, in place.
fn over_bg(bgra: &mut [u8], bg: [u8; 3]) {
    for p in bgra.chunks_exact_mut(4) {
        let inv = 255 - p[3] as u32; // premultiplied: result = colour + bg * (1 - alpha)
        for c in 0..3 {
            p[c] = (p[c] as u32 + bg[c] as u32 * inv / 255).min(255) as u8;
        }
        p[3] = 255;
    }
}

fn meta_u(q: &IWICMetadataQueryReader, name: PCWSTR) -> Option<u32> {
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    unsafe {
        let mut v = PROPVARIANT::default();
        q.GetMetadataByName(name, &mut v).ok()?;
        u16::try_from(&v).map(u32::from).ok() // PropVariantToUInt16 also takes the one byte values (Disposal)
    }
}

/// An animated GIF: each frame is drawn onto a canvas the size of the logical screen, honouring the frame's position and what
/// to do with it afterwards (leave, clear to transparent, restore what was there). Memory is capped: a very long GIF is cut.
fn gif_frames(f: &IWICImagingFactory, dec: &IWICBitmapDecoder, n: u32, bg: [u8; 3]) -> Result<(i32, i32, Vec<(Vec<u8>, u32)>)> {
    unsafe {
        let ls = dec.GetMetadataQueryReader().ok();
        let first = dec.GetFrame(0)?;
        let (mut fw0, mut fh0) = (0u32, 0u32);
        first.GetSize(&mut fw0, &mut fh0)?;
        let lw = ls.as_ref().and_then(|q| meta_u(q, w!("/logscrdesc/Width"))).filter(|&v| v > 0).unwrap_or(fw0) as usize;
        let lh = ls.as_ref().and_then(|q| meta_u(q, w!("/logscrdesc/Height"))).filter(|&v| v > 0).unwrap_or(fh0) as usize;
        let mut canvas = vec![0u8; lw * lh * 4];
        let max = ((400usize << 20) / (lw * lh * 4).max(1)).clamp(2, n as usize);
        let mut out = Vec::new();
        for i in 0..(n as usize).min(max) {
            let frame = dec.GetFrame(i as u32)?;
            let q = frame.GetMetadataQueryReader().ok();
            let get = |name: PCWSTR| q.as_ref().and_then(|q| meta_u(q, name));
            let (left, top) = (get(w!("/imgdesc/Left")).unwrap_or(0) as usize, get(w!("/imgdesc/Top")).unwrap_or(0) as usize);
            let delay = get(w!("/grctlext/Delay")).unwrap_or(10) * 10;
            let delay = if delay <= 10 { 100 } else { delay }; // browsers show 0 and 1/100 s as 1/10 s
            let disposal = get(w!("/grctlext/Disposal")).unwrap_or(0);
            let conv = f.CreateFormatConverter()?;
            conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            let (mut fw, mut fh) = (0u32, 0u32);
            frame.GetSize(&mut fw, &mut fh)?;
            let mut px = vec![0u8; fw as usize * fh as usize * 4];
            conv.CopyPixels(std::ptr::null(), fw * 4, &mut px)?;
            let saved = (disposal == 3).then(|| canvas.clone());
            for y in 0..fh as usize {
                for x in 0..fw as usize {
                    let (cx, cy) = (left + x, top + y);
                    if cx >= lw || cy >= lh {
                        continue;
                    }
                    let s = &px[(y * fw as usize + x) * 4..][..4];
                    let d = &mut canvas[(cy * lw + cx) * 4..][..4];
                    let inv = 255 - s[3] as u32;
                    for c in 0..4 {
                        d[c] = (s[c] as u32 + d[c] as u32 * inv / 255).min(255) as u8;
                    }
                }
            }
            let mut shown = canvas.clone();
            over_bg(&mut shown, bg);
            out.push((shown, delay));
            match disposal {
                2 => {
                    for y in top..(top + fh as usize).min(lh) {
                        for x in left..(left + fw as usize).min(lw) {
                            canvas[(y * lw + x) * 4..][..4].fill(0);
                        }
                    }
                }
                3 => canvas = saved.unwrap_or(canvas),
                _ => {}
            }
        }
        Ok((lw as i32, lh as i32, out))
    }
}

/// Call once on every thread that decodes.
pub fn com_init() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

/// EXIF orientation (1..8) -> the WIC transform that makes the picture upright.
fn transform(orientation: u16) -> i32 {
    match orientation {
        2 => 8,      // mirrored
        3 => 2,      // 180
        4 => 16,     // mirrored vertically
        5 => 1 | 8,  // transpose
        6 => 1,      // 90 clockwise
        7 => 3 | 8,  // transverse
        8 => 3,      // 90 counter-clockwise
        _ => 0,
    }
}

pub fn decode(path: &str, bg: [u8; 3]) -> Result<Img> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let dec = f.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let frames = dec.GetFrameCount().unwrap_or(1);
        if frames > 1 && dec.GetContainerFormat().is_ok_and(|g| g == GUID_ContainerFormatGif) {
            let (w, h, fr) = gif_frames(&f, &dec, frames, bg)?;
            let bgra = fr.first().map(|f| f.0.clone()).unwrap_or_default();
            return Ok(Img { w, h, bgra, frames: fr, cur: 0 });
        }
        let frame = dec.GetFrame(0)?;
        let orientation = frame
            .GetMetadataQueryReader()
            .and_then(|q| {
                let mut v = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::default();
                q.GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut v)?;
                u16::try_from(&v)
            })
            .unwrap_or(1);
        let conv = f.CreateFormatConverter()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut src: IWICBitmapSource = conv.cast()?;
        let t = transform(orientation);
        if t != 0 {
            let r = f.CreateBitmapFlipRotator()?;
            r.Initialize(&src, WICBitmapTransformOptions(t))?;
            src = r.cast()?;
        }
        let (mut w, mut h) = (0u32, 0u32);
        src.GetSize(&mut w, &mut h)?;
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        src.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
        over_bg(&mut bgra, bg);
        Ok(Img { w: w as i32, h: h as i32, bgra, frames: Vec::new(), cur: 0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2x1 PNG, left pixel opaque red, right pixel fully transparent: the right one must come out as the background.
    /// A hand made GIF: 2 x 1, two frames (red|blue, then blue|red), 0.1 s each.
    #[test]
    fn decodes_an_animated_gif_into_frames() {
        let mut g = b"GIF89a".to_vec();
        g.extend([2, 0, 1, 0, 0x80, 0, 0, 255, 0, 0, 0, 0, 255]);
        for data in [[0x44u8, 0x0A], [0x0C, 0x0A]] {
            g.extend([0x21, 0xF9, 4, 0, 10, 0, 0, 0]);
            g.extend([0x2C, 0, 0, 0, 0, 2, 0, 1, 0, 0]);
            g.extend([2, 2, data[0], data[1], 0]);
        }
        g.push(0x3B);
        let p = std::env::temp_dir().join("photoview-test.gif");
        std::fs::write(&p, g).unwrap();
        com_init();
        let mut i = decode(p.to_str().unwrap(), [0, 0, 0]).unwrap();
        assert_eq!((i.w, i.h, i.frames.len()), (2, 1, 2));
        assert_eq!(&i.px()[..4], &[0, 0, 255, 255], "frame 1, left pixel red (BGRA)");
        assert_eq!(i.advance(), Some(100));
        assert_eq!(&i.px()[..4], &[255, 0, 0, 255], "frame 2, left pixel blue");
        assert_eq!(i.advance(), Some(100));
    }

    #[test]
    fn decodes_png_and_composites_alpha_over_background() {
        // 8-bit RGBA, no interlace; IDAT built by hand (stored deflate block) so the test needs no image file.
        fn crc(d: &[u8]) -> u32 {
            let mut c = !0u32;
            for &b in d {
                c ^= b as u32;
                for _ in 0..8 {
                    c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
                }
            }
            !c
        }
        fn chunk(out: &mut Vec<u8>, ty: &[u8], data: &[u8]) {
            out.extend((data.len() as u32).to_be_bytes());
            let mut body = ty.to_vec();
            body.extend(data);
            out.extend(&body);
            out.extend(crc(&body).to_be_bytes());
        }
        let raw = [0u8, 255, 0, 0, 255, 0, 0, 0, 0]; // filter 0, red opaque, transparent
        let (mut a, mut b) = (1u32, 0u32);
        for &x in &raw {
            a = (a + x as u32) % 65521;
            b = (b + a) % 65521;
        }
        let mut z = vec![0x78, 0x01, 0x01, raw.len() as u8, 0, !(raw.len() as u8), 0xFF];
        z.extend(raw);
        z.extend(((b << 16) | a).to_be_bytes());
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        chunk(&mut png, b"IHDR", &[0, 0, 0, 2, 0, 0, 0, 1, 8, 6, 0, 0, 0]);
        chunk(&mut png, b"IDAT", &z);
        chunk(&mut png, b"IEND", &[]);
        let p = std::env::temp_dir().join("photoview-test.png");
        std::fs::write(&p, png).unwrap();
        com_init();
        let img = decode(p.to_str().unwrap(), [10, 20, 30]).unwrap();
        let _ = std::fs::remove_file(p);
        assert_eq!((img.w, img.h), (2, 1));
        assert_eq!(img.bgra[..4], [0, 0, 255, 255]); // BGRA of opaque red
        assert_eq!(img.bgra[4..8], [10, 20, 30, 255]); // the background, as given (BGR)
    }
}
