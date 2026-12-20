//! Dev tool: `cargo run --release --example preview -- <font library file> <out.png>` renders a
//! sample subtitle in each style over a busy background, and counts the rectangles the Windows
//! build would draw for each. The font library is the game's own and is not part of this project.
use subtitle_style_core::{font, layout, raster, rects, style::*};

fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn png(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
    let mut raw = Vec::new();
    for row in rgb.chunks(w as usize * 3) {
        raw.push(0);
        raw.extend(row);
    }
    let mut z = vec![0x78, 0x01];
    for (i, block) in raw.chunks(65535).enumerate() {
        let last = (i + 1) * 65535 >= raw.len();
        z.push(last as u8);
        z.extend((block.len() as u16).to_le_bytes());
        z.extend((!(block.len() as u16)).to_le_bytes());
        z.extend(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let mut c = kind.to_vec();
        c.extend(data);
        out.extend(&c);
        out.extend(crc32(&c).to_be_bytes());
    };
    let mut ihdr = w.to_be_bytes().to_vec();
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let lib = std::fs::read(&args[1]).expect("font library");
    let fonts = font::parse_fonts(&lib);
    let face = |n: &str| fonts.iter().find(|f| f.name() == n).expect("face");
    let text = "Ne kadar çok bulursak, o kadar iyi değer biçtirir; bize alıcı bulurum.";
    let out_h = 1440.0f32;
    let w = 2560u32;
    let s = |f: fn(&mut Style)| {
        let mut st = Style::default();
        f(&mut st);
        st
    };
    let rows: Vec<Style> = vec![
        s(|_| {}),
        s(|st| st.outline = Outline::Off),
        s(|st| st.weight = Weight::Bold),
        s(|st| st.shadow = true),
        s(|st| { st.outline = Outline::Off; st.shadow = true; }),
        s(|st| st.backdrop = Backdrop::Light),
        s(|st| { st.backdrop = Backdrop::Dark; st.outline = Outline::Off; st.color = Color::White; }),
        s(|st| { st.size = Size::Small; st.color = Color::White; }),
        s(|st| { st.size = Size::ExtraLarge; st.outline = Outline::Thick; st.color = Color::Orange; }),
    ];
    let row_h = 110u32;
    let h = row_h * rows.len() as u32;
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let v = (((x as f32 / 37.0).sin() * (y as f32 / 23.0).cos()) * 0.5 + 0.5) * 255.0;
            rgb.extend([(v * 0.9) as u8, 230, (255.0 - v) as u8]);
        }
    }
    for (i, st) in rows.iter().enumerate() {
        let f = face(if st.weight == Weight::Bold { "robin_pro_bold" } else { "robin_pro_regular" });
        let px = (out_h * 52.0 / 2160.0 * size_scale(st.size)).round();
        let lines = layout::wrap(f, text, px, w as f32 * 0.62);
        let as_drawn = if st.weight == Weight::Bold { Style { weight: Weight::Normal, ..*st } } else { *st };
        let t0 = std::time::Instant::now();
        let img = raster::render(f, &lines, px, as_drawn);
        let ms = t0.elapsed();
        let n = rects::rects(&img).len();
        println!("{st:?}\n   {}x{} rendered in {ms:?}, {n} rectangles", img.w, img.h);
        let (ox, oy) = ((w - img.w) / 2, i as u32 * row_h + (row_h.saturating_sub(img.h)) / 2);
        for y in 0..img.h.min(row_h) {
            for x in 0..img.w {
                let p = &img.rgba[((y * img.w + x) * 4) as usize..][..4];
                let a = f32::from(p[3]) / 255.0;
                let o = (((oy + y) * w + ox + x) * 3) as usize;
                for k in 0..3 {
                    rgb[o + k] = (f32::from(p[k]) * a + f32::from(rgb[o + k]) * (1.0 - a)) as u8;
                }
            }
        }
    }
    std::fs::write(&args[2], png(w, h, &rgb)).expect("write png");
}
