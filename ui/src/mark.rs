type Segment = (i16, i16, i16, i16);

pub(super) fn design(_name: &str) -> ([u8; 3], &'static [Segment]) {
    let color = [94, 226, 219];
    let lines: &[Segment] = &[
        (32, 11, 43, 14),
        (43, 14, 50, 22),
        (50, 22, 53, 32),
        (53, 32, 50, 42),
        (50, 42, 43, 50),
        (43, 50, 32, 53),
        (32, 53, 21, 50),
        (21, 50, 14, 42),
        (14, 42, 11, 32),
        (11, 32, 14, 22),
        (14, 22, 21, 14),
        (21, 14, 32, 11),
        (32, 11, 24, 22),
        (24, 22, 22, 32),
        (22, 32, 24, 42),
        (24, 42, 32, 53),
        (32, 53, 40, 42),
        (40, 42, 42, 32),
        (42, 32, 40, 22),
        (40, 22, 32, 11),
        (11, 32, 53, 32),
    ];
    (color, lines)
}

pub fn pixels(name: &str) -> Vec<u8> {
    let (color, lines) = design(name);
    let mut pixels = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            let (x, y) = (x as f32, y as f32);
            let outside = (x - x.clamp(14., 49.)).hypot(y - y.clamp(14., 49.)) > 14.;
            let distance = lines
                .iter()
                .map(|&(x1, y1, x2, y2)| {
                    let (a, b) = (x - x1 as f32, y - y1 as f32);
                    let (dx, dy) = ((x2 - x1) as f32, (y2 - y1) as f32);
                    let p = ((a * dx + b * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
                    (a - dx * p).hypot(b - dy * p)
                })
                .fold(64., f32::min);
            let coverage = (2.65 - distance).clamp(0., 1.);
            for (bg, fg) in [17u8, 26, 40].iter().zip(color) {
                pixels.push((*bg as f32 * (1. - coverage) + fg as f32 * coverage) as u8);
            }
            pixels.push(if outside { 0 } else { 255 });
        }
    }
    pixels
}
