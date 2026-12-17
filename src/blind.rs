//! A roller blind for Blank: linen fabric with a weighted bottom rail, hanging from a
//! cassette at the top of the screen. Drawn in code, so it is sharp at any size.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::AllocAnyThread;
use objc2_app_kit::{NSBezierPath, NSColor, NSGradient, NSImage};
use objc2_foundation::{NSPoint, NSRect, NSSize};

/// Height of the cassette the blind rolls out of.
pub const CASSETTE: f64 = 30.0;
/// Height of the bottom rail.
const RAIL: f64 = 22.0;

fn rgb(r: f64, g: f64, b: f64, a: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, a)
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

fn gradient(r: NSRect, from: &NSColor, to: &NSColor, angle: f64) {
    if let Some(g) = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), from, to) {
        g.drawInRect_angle(r, angle);
    }
}

/// Brushed aluminum, lit from above: a band of gradients across the height.
fn metal(r: NSRect) {
    let h = r.size.height;
    let bands = [
        (0.0, 0.35, rgb(0.42, 0.44, 0.47, 1.0), rgb(0.70, 0.72, 0.75, 1.0)),
        (0.35, 0.6, rgb(0.70, 0.72, 0.75, 1.0), rgb(0.93, 0.94, 0.95, 1.0)),
        (0.6, 0.85, rgb(0.93, 0.94, 0.95, 1.0), rgb(0.78, 0.80, 0.83, 1.0)),
        (0.85, 1.0, rgb(0.78, 0.80, 0.83, 1.0), rgb(0.55, 0.57, 0.60, 1.0)),
    ];
    for (a, b, from, to) in bands {
        gradient(rect(r.origin.x, r.origin.y + a * h, r.size.width, (b - a) * h), &from, &to, 90.0);
    }
}

/// The fabric and its bottom rail, the full size of the screen. The rail is at the bottom
/// of the image; shown bottom-aligned in a growing view, the blind seems to unroll.
pub fn fabric(width: f64, height: f64) -> Retained<NSImage> {
    let handler = RcBlock::new(move |_r: NSRect| -> Bool {
        // Linen, a touch warmer toward the bottom where the light from the room falls.
        gradient(rect(0.0, 0.0, width, height), &rgb(0.80, 0.76, 0.68, 1.0), &rgb(0.86, 0.83, 0.77, 1.0), 90.0);
        // The weave: faint horizontal and vertical threads.
        let weave = NSBezierPath::bezierPath();
        weave.setLineWidth(1.0);
        let mut y = RAIL;
        while y < height {
            weave.moveToPoint(NSPoint::new(0.0, y));
            weave.lineToPoint(NSPoint::new(width, y));
            y += 3.0;
        }
        rgb(1.0, 1.0, 1.0, 0.05).setStroke();
        weave.stroke();
        let warp = NSBezierPath::bezierPath();
        warp.setLineWidth(1.0);
        let mut x = 0.0;
        while x < width {
            warp.moveToPoint(NSPoint::new(x, RAIL));
            warp.lineToPoint(NSPoint::new(x, height));
            x += 4.0;
        }
        rgb(0.4, 0.33, 0.25, 0.035).setStroke();
        warp.stroke();
        // Shade at the sides, where the fabric curls a little.
        let edge = width * 0.06;
        gradient(rect(0.0, 0.0, edge, height), &rgb(0.0, 0.0, 0.0, 0.18), &rgb(0.0, 0.0, 0.0, 0.0), 0.0);
        gradient(rect(width - edge, 0.0, edge, height), &rgb(0.0, 0.0, 0.0, 0.18), &rgb(0.0, 0.0, 0.0, 0.0), 180.0);
        // The rail casts a soft shadow up onto the fabric.
        gradient(rect(0.0, RAIL, width, 14.0), &rgb(0.0, 0.0, 0.0, 0.22), &rgb(0.0, 0.0, 0.0, 0.0), 90.0);
        // Bottom rail, with a pull handle in the middle.
        metal(rect(0.0, 0.0, width, RAIL));
        let handle = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect(width / 2.0 - 34.0, 3.0, 68.0, 16.0), 8.0, 8.0);
        rgb(0.18, 0.19, 0.21, 1.0).setFill();
        handle.fill();
        let grip = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect(width / 2.0 - 24.0, 8.0, 48.0, 6.0), 3.0, 3.0);
        rgb(0.42, 0.44, 0.47, 1.0).setFill();
        grip.fill();
        Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(width, height), false, &handler)
}

/// The cassette at the top that the blind unrolls from.
pub fn cassette(width: f64) -> Retained<NSImage> {
    let handler = RcBlock::new(move |_r: NSRect| -> Bool {
        metal(rect(0.0, 0.0, width, CASSETTE));
        // A dark slot along the bottom, where the fabric comes out.
        rgb(0.08, 0.08, 0.09, 1.0).setFill();
        NSBezierPath::bezierPathWithRect(rect(0.0, 0.0, width, 3.0)).fill();
        // End caps.
        for x in [0.0, width - 16.0] {
            rgb(0.22, 0.23, 0.25, 1.0).setFill();
            NSBezierPath::bezierPathWithRect(rect(x, 0.0, 16.0, CASSETTE)).fill();
        }
        Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(width, CASSETTE), false, &handler)
}

/// How far down the blind is (0..1) at progress p (0..1): a quick pull that eases in,
/// then a small bounce as the rail settles.
pub fn drop(p: f64) -> f64 {
    if p < 0.82 {
        let t = p / 0.82;
        t * t * (3.0 - 2.0 * t)
    } else {
        let t = (p - 0.82) / 0.18;
        1.0 - 0.025 * (t * std::f64::consts::PI).sin()
    }
}
