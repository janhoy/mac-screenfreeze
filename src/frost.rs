//! Ice crystals that creep in from the edges of the screen, like a window freezing in winter.
//!
//! The crystals are generated once per freeze as line segments, each knowing how far from
//! its root it starts. A frame at progress t (0..1) draws every segment up to t of the
//! longest reach, so the frost grows inward from all sides.

use std::f64::consts::PI;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::AllocAnyThread;
use objc2_app_kit::{NSBezierPath, NSColor, NSGradient, NSImage, NSLineCapStyle};
use objc2_foundation::{NSPoint, NSRect, NSSize};

struct Seg {
    a: (f64, f64),
    b: (f64, f64),
    /// Distance from the crystal's root to `a`, along the crystal.
    d0: f64,
    len: f64,
    /// 0 = stem, 1 = branch, 2 = twig: thinner and fainter.
    class: usize,
}

pub struct Frost {
    size: (f64, f64),
    segs: Vec<Seg>,
    reach: f64,
    /// How strong the edge haze is, 0..1.
    haze: f64,
}

/// A small deterministic random generator; good enough for crystals.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
}

impl Frost {
    /// Fine frost: many tiny six-armed ice crystals, thick at the edges and thinning out
    /// toward the middle, appearing from the edges inward.
    pub fn small(width: f64, height: f64, seed: u64) -> Frost {
        let mut rng = Rng(seed | 1);
        let mut segs = Vec::new();
        let short = width.min(height);
        let count = ((width + height) / 2.2) as usize;
        for _ in 0..count {
            // Distance in from the nearest edge: mostly close to it, a few further in.
            let inset = -(1.0 - rng.next()).ln() * short * 0.045;
            if inset > short * 0.35 {
                continue;
            }
            let (x, y) = match (rng.next() * 4.0) as u32 {
                0 => (rng.range(0.0, width), inset),
                1 => (rng.range(0.0, width), height - inset),
                2 => (inset, rng.range(0.0, height)),
                _ => (width - inset, rng.range(0.0, height)),
            };
            // Crystals in the corners are nearer two edges: reach them first.
            let edge = x.min(width - x).min(y).min(height - y);
            let size = rng.range(3.0, 11.0) * (1.0 - edge / (short * 0.5)).max(0.35);
            let turn = rng.range(0.0, PI / 3.0);
            for arm in 0..6 {
                let a = turn + arm as f64 * PI / 3.0;
                let tip = (x + size * a.cos(), y + size * a.sin());
                segs.push(Seg { a: (x, y), b: tip, d0: edge, len: size, class: 2 });
                // A pair of tiny barbs halfway out.
                let mid = (x + size * 0.55 * a.cos(), y + size * 0.55 * a.sin());
                for side in [-1.0, 1.0] {
                    let b = a + side * PI / 3.0;
                    let bl = size * 0.32;
                    segs.push(Seg {
                        a: mid,
                        b: (mid.0 + bl * b.cos(), mid.1 + bl * b.sin()),
                        d0: edge + size * 0.55,
                        len: bl,
                        class: 2,
                    });
                }
            }
        }
        let reach = segs.iter().map(|s| s.d0 + s.len).fold(0.0, f64::max);
        Frost { size: (width, height), segs, reach, haze: 0.5 }
    }

    /// Big frost: branching crystals creeping in from every edge, longest in the corners.
    pub fn new(width: f64, height: f64, seed: u64) -> Frost {
        let mut rng = Rng(seed | 1);
        let mut segs = Vec::new();
        let short = width.min(height);
        let spacing = (short / 26.0).max(22.0);

        // Roots along all four edges, each growing inward; longer toward the corners,
        // where frost gathers first on a real window.
        let edges: [((f64, f64), (f64, f64), f64); 4] = [
            ((0.0, 0.0), (width, 0.0), PI / 2.0),       // bottom, grows up
            ((0.0, height), (width, height), -PI / 2.0), // top, grows down
            ((0.0, 0.0), (0.0, height), 0.0),           // left, grows right
            ((width, 0.0), (width, height), PI),        // right, grows left
        ];
        for (start, end, inward) in edges {
            let edge_len = ((end.0 - start.0).powi(2) + (end.1 - start.1).powi(2)).sqrt();
            let mut s = rng.range(0.0, spacing);
            while s < edge_len {
                let f = s / edge_len;
                let x = start.0 + (end.0 - start.0) * f;
                let y = start.1 + (end.1 - start.1) * f;
                let corner = 1.0 - (f.min(1.0 - f) / 0.22).min(1.0); // 1 at a corner, 0 mid-edge
                let len = short * rng.range(0.035, 0.1) * (1.0 + 2.2 * corner * corner);
                let angle = inward + rng.range(-0.6, 0.6);
                grow(&mut segs, &mut rng, (x, y), angle, len, 0.0, 0);
                s += spacing * rng.range(0.55, 1.25);
            }
        }
        let reach = segs.iter().map(|s| s.d0 + s.len).fold(0.0, f64::max);
        Frost { size: (width, height), segs, reach, haze: 1.0 }
    }

    /// The frost at progress t (0..1), as an image the size of the screen.
    pub fn image(self: &Rc<Self>, t: f64) -> Retained<NSImage> {
        let frost = self.clone();
        let handler = RcBlock::new(move |_rect: NSRect| -> Bool {
            frost.draw(t);
            Bool::YES
        });
        NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(self.size.0, self.size.1), false, &handler)
    }

    fn draw(&self, t: f64) {
        let (w, h) = self.size;
        // A faint haze along the edges, thickening as the frost grows.
        let haze = w.min(h) * 0.10 * t * self.haze.max(0.01);
        if haze > 1.0 {
            let edge = NSColor::colorWithSRGBRed_green_blue_alpha(0.86, 0.93, 1.0, 0.22 * self.haze);
            let clear = NSColor::colorWithSRGBRed_green_blue_alpha(0.86, 0.93, 1.0, 0.0);
            if let Some(g) = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &edge, &clear) {
                g.drawInRect_angle(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, haze)), 90.0);
                g.drawInRect_angle(NSRect::new(NSPoint::new(0.0, h - haze), NSSize::new(w, haze)), 270.0);
                g.drawInRect_angle(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(haze, h)), 0.0);
                g.drawInRect_angle(NSRect::new(NSPoint::new(w - haze, 0.0), NSSize::new(haze, h)), 180.0);
            }
        }

        let limit = t * self.reach;
        // Each class is stroked twice: a soft steel-blue edge, so the frost shows on light
        // slides too, then the icy white crystal on top.
        let styles = [(3.0, 0.85), (2.0, 0.72), (1.2, 0.6)];
        for (class, (width, alpha)) in styles.iter().enumerate() {
            let path = NSBezierPath::bezierPath();
            path.setLineCapStyle(NSLineCapStyle::Round);
            for s in self.segs.iter().filter(|s| s.class == class && s.d0 < limit) {
                let f = ((limit - s.d0) / s.len).min(1.0);
                path.moveToPoint(NSPoint::new(s.a.0, s.a.1));
                path.lineToPoint(NSPoint::new(s.a.0 + (s.b.0 - s.a.0) * f, s.a.1 + (s.b.1 - s.a.1) * f));
            }
            path.setLineWidth(width + 2.5);
            NSColor::colorWithSRGBRed_green_blue_alpha(0.22, 0.42, 0.62, 0.22).setStroke();
            path.stroke();
            path.setLineWidth(*width);
            NSColor::colorWithSRGBRed_green_blue_alpha(0.94, 0.98, 1.0, *alpha).setStroke();
            path.stroke();
        }
    }
}

/// A dendrite: a slightly wandering stem with side branches at about ±60°.
fn grow(segs: &mut Vec<Seg>, rng: &mut Rng, root: (f64, f64), angle: f64, len: f64, d0: f64, depth: usize) {
    let step = 9.0_f64.max(len / 10.0);
    let mut p = root;
    let mut a = angle;
    let mut d = 0.0;
    let mut next_branch = rng.range(12.0, 30.0).min(len * 0.3);
    while d < len {
        let l = step.min(len - d);
        let q = (p.0 + l * a.cos(), p.1 + l * a.sin());
        segs.push(Seg { a: p, b: q, d0: d0 + d, len: l, class: depth.min(2) });
        p = q;
        d += l;
        a += rng.range(-0.08, 0.08);
        if depth < 2 && d >= next_branch && d < len * 0.9 {
            let rest = len - d;
            for side in [-1.0, 1.0] {
                if rng.next() < 0.85 {
                    let blen = (rest * rng.range(0.25, 0.5)).min(len * 0.4);
                    let turn = side * rng.range(0.9, 1.2);
                    grow(segs, rng, p, a + turn, blen, d0 + d, depth + 1);
                }
            }
            next_branch = d + rng.range(14.0, 34.0);
        }
    }
}

/// Write a few frames of the frost, and the roller blind, as PNGs into `dir` (a
/// development aid).
pub fn render_frames(dir: &str, width: f64, height: f64) {
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
    use objc2_foundation::NSDictionary;
    let save = |img: &NSImage, name: &str| {
        let Some(tiff) = img.TIFFRepresentation() else { return };
        let Some(rep) = NSBitmapImageRep::imageRepWithData(&tiff) else { return };
        if let Some(png) = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) } {
            let path = format!("{dir}/{name}.png");
            let _ = std::fs::write(&path, png.to_vec());
            println!("{path}");
        }
    };
    save(&crate::blind::fabric(width, height), "blind-fabric");
    save(&crate::blind::cassette(width), "blind-cassette");
    for (name, frost) in [("big", Frost::new(width, height, 0x5eed)), ("small", Frost::small(width, height, 0x5eed))] {
    let frost = Rc::new(frost);
    for t in [0.15, 0.35, 0.6, 1.0] {
        let img = frost.image(t);
        let Some(tiff) = img.TIFFRepresentation() else { continue };
        let Some(rep) = NSBitmapImageRep::imageRepWithData(&tiff) else { continue };
        let png = unsafe {
            rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
        };
        if let Some(png) = png {
            let path = format!("{dir}/frost-{name}-{:03}.png", (t * 100.0) as u32);
            let _ = std::fs::write(&path, png.to_vec());
            println!("{path}");
        }
    }
    }
}
