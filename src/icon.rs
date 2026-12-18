//! Procedurally drawn application icon. Dependency-free so that `build.rs`
//! can include this file (`#[path = "src/icon.rs"]`) to produce the `.ico`
//! embedded in the executable and the raw RGBA the app shows (window icon,
//! start page, About), so that nothing is rasterised at start-up.
//!
//! Replace `sample` with the app's own drawing; keep `rgba`, `ico` and
//! `ICO_SIZES`, which build.rs, `--export-icon` and `ui::app_icon` rely on.

// build.rs and the app use different parts.
#![allow(dead_code)]

/// Sizes in the `.ico` of the executable.
pub const ICO_SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

/// Straight RGBA, channels 0..1.
type Rgba = [f32; 4];

fn hex(c: u32) -> Rgba {
    let ch = |s: u32| ((c >> s) & 0xff) as f32 / 255.0;
    [ch(16), ch(8), ch(0), 1.0]
}

fn with_alpha(c: Rgba, a: f32) -> Rgba {
    [c[0], c[1], c[2], c[3] * a.clamp(0.0, 1.0)]
}

/// Paint `top` over `under`.
fn over(under: Rgba, top: Rgba) -> Rgba {
    let a = top[3] + under[3] * (1.0 - top[3]);
    if a <= 0.0 {
        return [0.0; 4];
    }
    let mut out = [0.0, 0.0, 0.0, a];
    for i in 0..3 {
        out[i] = (top[i] * top[3] + under[i] * under[3] * (1.0 - top[3])) / a;
    }
    out
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Signed distance from `(x, y)` to a box from `min` to `max` with corners
/// rounded by `r` (negative inside).
fn rounded_box(x: f32, y: f32, min: (f32, f32), max: (f32, f32), r: f32) -> f32 {
    let (cx, cy) = ((min.0 + max.0) / 2.0, (min.1 + max.1) / 2.0);
    let (hx, hy) = ((max.0 - min.0) / 2.0 - r, (max.1 - min.1) / 2.0 - r);
    let qx = (x - cx).abs() - hx;
    let qy = (y - cy).abs() - hy;
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// Distance from `(x, y)` to the segment from `a` to `b`.
fn segment(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (px, py) = (x - a.0, y - a.1);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((px - dx * t).powi(2) + (py - dy * t).powi(2)).sqrt()
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// The colour of the icon at `(x, y)`, both in 0..1 of the icon's side;
/// `px` is the size of a pixel of the layer drawn, in the same units.
///
/// Signed distance to the triangle `a`, `b`, `c` (negative inside).
fn triangle(x: f32, y: f32, a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    let edge = segment(x, y, a, b)
        .min(segment(x, y, b, c))
        .min(segment(x, y, c, a));
    let side = |p: (f32, f32), q: (f32, f32)| (q.0 - p.0) * (y - p.1) - (q.1 - p.1) * (x - p.0);
    let (s1, s2, s3) = (side(a, b), side(b, c), side(c, a));
    let inside = (s1 >= 0.0 && s2 >= 0.0 && s3 >= 0.0) || (s1 <= 0.0 && s2 <= 0.0 && s3 <= 0.0);
    if inside { -edge } else { edge }
}

/// A dark plate lit from above, on it a ring of fire (the zero of Quake
/// Zero) and a light play triangle in it: the launch. A soft shadow under
/// the plate. Layers of 24 px and less draw the ring thicker and the
/// triangle larger, so they still read at 16.
fn sample(x: f32, y: f32, px: f32) -> Rgba {
    // A pixel-wide edge: crisp in every layer.
    let cover = |d: f32| (0.5 - d / px).clamp(0.0, 1.0);
    let small = px >= 1.0 / 24.0;
    let (lo, hi) = (0.06, 0.94);
    let radius = 0.21;
    let mut c = [0.0; 4];

    // The shadow, soft and below.
    let shadow = rounded_box(x, y, (lo + 0.02, lo + 0.04), (hi - 0.02, hi + 0.03), radius);
    c = over(
        c,
        with_alpha(hex(0x000000), 0.30 * smoothstep(0.05, -0.03, shadow)),
    );

    // The plate: a lit rim, warm charcoal lighter at the top.
    let plate = rounded_box(x, y, (lo, lo), (hi, hi), radius);
    c = over(c, with_alpha(hex(0x5a524b), cover(plate)));
    let inner = rounded_box(x, y, (lo + px, lo + px), (hi - px, hi - px), radius - px);
    let t = (y - lo) / (hi - lo);
    c = over(
        c,
        with_alpha(mix(hex(0x3b3530), hex(0x16120f), t), cover(inner)),
    );
    // A glow of the ring on the plate.
    let d = ((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt();
    if !small {
        let glow = 0.22 * smoothstep(0.42, 0.24, d);
        c = over(c, with_alpha(hex(0xff6a1a), glow * cover(inner).min(1.0)));
    }

    // The ring, amber at the top left to red at the bottom right.
    let (ring_r, ring_half) = if small { (0.285, 0.075) } else { (0.28, 0.058) };
    let ring = (d - ring_r).abs() - ring_half;
    let along = ((x - 0.22) + (y - 0.22)) / 1.12;
    let fire = mix(hex(0xffb347), hex(0xe8402a), along);
    c = over(c, with_alpha(fire, cover(ring)));

    // The play triangle, its centre of mass at the ring's centre.
    let s = if small { 1.18 } else { 1.0 };
    let p = |dx: f32, dy: f32| (0.5 + dx * s, 0.5 + dy * s);
    let tri = triangle(x, y, p(-0.085, -0.13), p(-0.085, 0.13), p(0.145, 0.0)) - 0.012;
    c = over(c, with_alpha(hex(0xf6f1ea), cover(tri)));
    c
}

/// Straight (non-premultiplied) RGBA pixels, `size * size * 4` bytes, row
/// major from the top. 4x4 supersampling gives smooth edges.
pub fn rgba(size: u32) -> Vec<u8> {
    const SS: u32 = 4;
    let n = size as usize;
    let mut out = vec![0u8; n * n * 4];
    for py in 0..size {
        for px in 0..size {
            // Averaged premultiplied, so transparent samples add no colour.
            let mut acc = [0.0f32; 4];
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) / size as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) / size as f32;
                    let c = sample(x, y, 1.0 / size as f32);
                    for i in 0..3 {
                        acc[i] += c[i] * c[3];
                    }
                    acc[3] += c[3];
                }
            }
            let count = (SS * SS) as f32;
            let alpha = acc[3] / count;
            let i = (py as usize * n + px as usize) * 4;
            if alpha > 0.0 {
                for ch in 0..3 {
                    out[i + ch] = (acc[ch] / acc[3] * 255.0).round().clamp(0.0, 255.0) as u8;
                }
                out[i + 3] = (alpha * 255.0).round() as u8;
            }
        }
    }
    out
}

/// Encode the icon as a multi-resolution `.ico` (32-bit BMP entries).
/// qview stores the 256 px layer as PNG through the `png` crate instead:
/// ~50 KB an icon instead of ~306 KB.
pub fn ico(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| bmp_entry(s)).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]); // reserved, type = icon
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&s, img) in sizes.iter().zip(&images) {
        let dim = if s >= 256 { 0 } else { s as u8 };
        out.extend_from_slice(&[dim, dim, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bpp
        out.extend_from_slice(&(img.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        out.extend_from_slice(&img);
    }
    out
}

/// BITMAPINFOHEADER + bottom-up BGRA pixels + 1-bpp AND mask.
fn bmp_entry(size: u32) -> Vec<u8> {
    let px = rgba(size);
    let n = size as usize;
    let mask_stride = n.div_ceil(32) * 4;
    let mut out = Vec::with_capacity(40 + n * n * 4 + mask_stride * n);
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&(2 * size as i32).to_le_bytes()); // XOR + AND
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 24]); // compression .. colours important
    for y in (0..n).rev() {
        for x in 0..n {
            let i = (y * n + x) * 4;
            out.extend_from_slice(&[px[i + 2], px[i + 1], px[i], px[i + 3]]);
        }
    }
    // Alpha channel carries transparency; an all-zero AND mask is correct.
    out.resize(out.len() + mask_stride * n, 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_shape() {
        let px = rgba(64);
        assert_eq!(px.len(), 64 * 64 * 4);
        // The corner is transparent, the centre opaque.
        assert_eq!(px[3], 0);
        let c = ((32 * 64) + 32) * 4;
        assert_eq!(px[c + 3], 255);
        let ico = ico(&[16, 32]);
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 2, 0]);
    }

    /// The layers on a light and a dark ground, as `target/screens/icon.png`:
    /// `cargo test icon_sheet -- --ignored`.
    #[test]
    #[ignore]
    fn icon_sheet() {
        let sizes = [256u32, 64, 48, 32, 24, 20, 16];
        let width: u32 = sizes.iter().map(|s| s + 16).sum::<u32>() + 16;
        let height = 2 * (256 + 32);
        let mut sheet = vec![0u8; (width * height * 3) as usize];
        for (band, ground) in [[0xf3u8; 3], [0x1e; 3]].into_iter().enumerate() {
            let y0 = band as u32 * (256 + 32);
            for y in y0..y0 + 256 + 32 {
                for x in 0..width {
                    let i = ((y * width + x) * 3) as usize;
                    sheet[i..i + 3].copy_from_slice(&ground);
                }
            }
            let mut x0 = 16;
            for &s in &sizes {
                let px = rgba(s);
                for y in 0..s {
                    for x in 0..s {
                        let p = ((y * s + x) * 4) as usize;
                        let a = px[p + 3] as f32 / 255.0;
                        let i = (((y0 + 16 + y) * width + x0 + x) * 3) as usize;
                        for ch in 0..3 {
                            sheet[i + ch] = (px[p + ch] as f32 * a + ground[ch] as f32 * (1.0 - a))
                                .round() as u8;
                        }
                    }
                }
                x0 += s + 16;
            }
        }
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("screens");
        std::fs::create_dir_all(&dir).unwrap();
        let file = std::io::BufWriter::new(std::fs::File::create(dir.join("icon.png")).unwrap());
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&sheet)
            .unwrap();

        // The 256 px layer alone, for README's images/icon.png.
        let file =
            std::io::BufWriter::new(std::fs::File::create(dir.join("icon_256.png")).unwrap());
        let mut encoder = png::Encoder::new(file, 256, 256);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&rgba(256))
            .unwrap();
    }
}
