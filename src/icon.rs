//! Procedurally drawn application icon: a dark rounded plate with a Q of
//! fire, a glowing ring and a bright tail. Dependency-free so that `build.rs` can
//! include this file (`#[path = "src/icon.rs"]`) to produce the `.ico`
//! embedded in the executable and the PNG the app shows (title bar, About),
//! so that nothing is rasterised at start-up.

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

/// Signed distance to the bar from `a` to `b` with flat ends cut square to
/// it and `half` of its width on each side (negative inside).
fn bar(x: f32, y: f32, a: (f32, f32), b: (f32, f32), half: f32) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt();
    let (ux, uy) = (dx / len, dy / len);
    let (px, py) = (x - (a.0 + b.0) / 2.0, y - (a.1 + b.1) / 2.0);
    let along = (px * ux + py * uy).abs() - len / 2.0;
    let across = (px * uy - py * ux).abs() - half;
    let outside = (along.max(0.0).powi(2) + across.max(0.0).powi(2)).sqrt();
    outside + along.max(across).min(0.0)
}

/// The colour of the icon at `(x, y)`, both in 0..1 of the icon's side;
/// `px` is the size of a pixel of the layer drawn, in the same units.
///
/// A dark plate lit from above, on it a Q of fire: a ring (the zero of
/// Quake Zero) and a bright bar through its lower right, parted from the
/// ring by a gap of the plate's colour. A soft shadow under the plate.
/// Layers of 24 px and less draw the strokes thicker, so they still read
/// at 16.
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
    let plate_colour = mix(hex(0x3b3530), hex(0x16120f), t);
    c = over(c, with_alpha(plate_colour, cover(inner)));

    // The ring, a little up and left to leave room for the tail.
    let (cx, cy) = (0.465, 0.455);
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
    if !small {
        let glow = 0.14 * smoothstep(0.40, 0.2, d);
        c = over(c, with_alpha(hex(0xff6a1a), glow * cover(inner).min(1.0)));
    }
    let (ring_r, ring_half) = if small { (0.255, 0.085) } else { (0.245, 0.06) };
    let ring = (d - ring_r).abs() - ring_half;
    // Amber at the top left to red at the bottom right.
    let along = ((x - 0.2) + (y - 0.2)) / 1.1;
    c = over(
        c,
        with_alpha(mix(hex(0xffb347), hex(0xe8402a), along), cover(ring)),
    );

    // The tail: from inside the ring out across its lower right, cut free
    // of the ring by a gap, brighter than the ring.
    let (a, b) = ((0.56, 0.585), (0.815, 0.835));
    let half = if small { 0.08 } else { 0.058 };
    let tail = bar(x, y, a, b, half);
    let gap = if small { px } else { 0.03 };
    c = over(
        c,
        with_alpha(plate_colour, cover(tail - gap).min(cover(inner))),
    );
    let k = ((x - a.0) + (y - a.1)) / ((b.0 - a.0) + (b.1 - a.1));
    c = over(
        c,
        with_alpha(mix(hex(0xffc15a), hex(0xff4a22), k), cover(tail)),
    );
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
