use crc32fast::Hasher as Crc32Hasher;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use serde_json::Value;
use std::io::Write;

const IMG_W: usize = 1180;
const IMG_H: usize = 780;
const HEADER_H: usize = 70;
const PLOT_X0: usize = 22;
const PLOT_Y0: usize = 84;
const PLOT_X1: usize = IMG_W - 22;
const PLOT_Y1: usize = IMG_H - 64;
const PLOT_W: usize = PLOT_X1 - PLOT_X0;
const PLOT_H: usize = PLOT_Y1 - PLOT_Y0;

#[derive(Clone, Debug)]
pub struct SectorPolygonInput {
    pub name: String,
    pub color_hex: String,
    pub fill_opacity: f64,
    pub polygon_geojson: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct HeatPointInput {
    pub colonia_name: String,
    pub lat: f64,
    pub lng: f64,
    pub weight: i64,
}

#[derive(Clone, Debug)]
pub struct HeatmapRenderInput {
    pub title: String,
    pub subtitle: String,
    pub footer_note: String,
    pub sectors: Vec<SectorPolygonInput>,
    pub points: Vec<HeatPointInput>,
}

#[derive(Clone, Debug)]
struct GeoPolygon {
    outer: Vec<(f64, f64)>, // (lat, lng)
    holes: Vec<Vec<(f64, f64)>>,
}

#[derive(Clone, Debug)]
struct ParsedSectorShape {
    name: String,
    rgb: [u8; 3],
    fill_opacity: f64,
    polygons: Vec<GeoPolygon>,
}

#[derive(Clone, Copy, Debug)]
struct GeoBounds {
    min_lat: f64,
    max_lat: f64,
    min_lng: f64,
    max_lng: f64,
}

impl GeoBounds {
    fn empty() -> Self {
        Self {
            min_lat: f64::INFINITY,
            max_lat: f64::NEG_INFINITY,
            min_lng: f64::INFINITY,
            max_lng: f64::NEG_INFINITY,
        }
    }

    fn extend(&mut self, lat: f64, lng: f64) {
        if !lat.is_finite() || !lng.is_finite() || !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lng) {
            return;
        }
        self.min_lat = self.min_lat.min(lat);
        self.max_lat = self.max_lat.max(lat);
        self.min_lng = self.min_lng.min(lng);
        self.max_lng = self.max_lng.max(lng);
    }

    fn is_valid(&self) -> bool {
        self.min_lat.is_finite()
            && self.max_lat.is_finite()
            && self.min_lng.is_finite()
            && self.max_lng.is_finite()
            && self.max_lat >= self.min_lat
            && self.max_lng >= self.min_lng
    }
}

fn parse_ring_coords(arr: &[Value]) -> Vec<(f64, f64)> {
    let mut ring = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(pair) = item.as_array() else {
            continue;
        };
        if pair.len() < 2 {
            continue;
        }
        let (Some(lng), Some(lat)) = (pair[0].as_f64(), pair[1].as_f64()) else {
            continue;
        };
        if lat.is_finite()
            && lng.is_finite()
            && (-90.0..=90.0).contains(&lat)
            && (-180.0..=180.0).contains(&lng)
        {
            ring.push((lat, lng));
        }
    }
    ring
}

fn parse_polygon_rings(rings_val: &[Value]) -> Option<GeoPolygon> {
    let outer_raw = rings_val.first()?.as_array()?;
    let outer = parse_ring_coords(outer_raw);
    if outer.len() < 3 {
        return None;
    }
    let mut holes = Vec::new();
    for h_val in rings_val.iter().skip(1) {
        if let Some(h_arr) = h_val.as_array() {
            let hole = parse_ring_coords(h_arr);
            if hole.len() >= 3 {
                holes.push(hole);
            }
        }
    }
    Some(GeoPolygon { outer, holes })
}

fn collect_geojson_polygons(val: &Value, out: &mut Vec<GeoPolygon>) {
    let Some(obj) = val.as_object() else {
        return;
    };
    let gtype = obj.get("type").and_then(Value::as_str).unwrap_or("");
    match gtype {
        "Polygon" => {
            if let Some(coords) = obj.get("coordinates").and_then(Value::as_array)
                && let Some(poly) = parse_polygon_rings(coords)
            {
                out.push(poly);
            }
        }
        "MultiPolygon" => {
            if let Some(polys) = obj.get("coordinates").and_then(Value::as_array) {
                for p in polys {
                    if let Some(rings) = p.as_array()
                        && let Some(poly) = parse_polygon_rings(rings)
                    {
                        out.push(poly);
                    }
                }
            }
        }
        "GeometryCollection" => {
            if let Some(geoms) = obj.get("geometries").and_then(Value::as_array) {
                for g in geoms {
                    collect_geojson_polygons(g, out);
                }
            }
        }
        "Feature" => {
            if let Some(geom) = obj.get("geometry") {
                collect_geojson_polygons(geom, out);
            }
        }
        "FeatureCollection" => {
            if let Some(feats) = obj.get("features").and_then(Value::as_array) {
                for f in feats {
                    collect_geojson_polygons(f, out);
                }
            }
        }
        _ => {}
    }
}

fn parse_hex_rgb(hex: &str) -> [u8; 3] {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6
        && clean.is_ascii()
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        )
    {
        return [r, g, b];
    }
    [0x00, 0x80, 0xFF]
}

fn parse_sectors(sectors: &[SectorPolygonInput]) -> Vec<ParsedSectorShape> {
    let mut parsed = Vec::new();
    for s in sectors {
        let Some(geom) = s.polygon_geojson.as_ref() else {
            continue;
        };
        let mut polygons = Vec::new();
        collect_geojson_polygons(geom, &mut polygons);
        if polygons.is_empty() {
            continue;
        }
        parsed.push(ParsedSectorShape {
            name: s.name.trim().to_string(),
            rgb: parse_hex_rgb(&s.color_hex),
            fill_opacity: s.fill_opacity.clamp(0.1, 0.85),
            polygons,
        });
    }
    parsed
}

struct GeoProjector {
    min_lng: f64,
    max_lat: f64,
    px_per_deg_lng: f64,
    px_per_deg_lat: f64,
    offset_x: f64,
    offset_y: f64,
}

impl GeoProjector {
    fn from_bounds(bounds: GeoBounds, x0: usize, y0: usize, w: usize, h: usize) -> Self {
        let mid_lat = 0.5 * (bounds.min_lat + bounds.max_lat);
        let cos_lat = mid_lat.to_radians().cos().abs().max(0.25);

        let raw_dlng = (bounds.max_lng - bounds.min_lng).max(0.004);
        let raw_dlat = (bounds.max_lat - bounds.min_lat).max(0.004);

        let pad_lng = raw_dlng * 0.08;
        let pad_lat = raw_dlat * 0.08;

        let min_lng = bounds.min_lng - pad_lng;
        let max_lng = bounds.max_lng + pad_lng;
        let min_lat = bounds.min_lat - pad_lat;
        let max_lat = bounds.max_lat + pad_lat;

        let span_x = (max_lng - min_lng) * cos_lat;
        let span_y = max_lat - min_lat;

        let inner_w = (w.saturating_sub(24)) as f64;
        let inner_h = (h.saturating_sub(24)) as f64;
        let scale = (inner_w / span_x).min(inner_h / span_y);

        let drawn_w = span_x * scale;
        let drawn_h = span_y * scale;
        let offset_x = (x0 as f64) + ((w as f64) - drawn_w) * 0.5;
        let offset_y = (y0 as f64) + ((h as f64) - drawn_h) * 0.5;

        Self {
            min_lng,
            max_lat,
            px_per_deg_lng: scale * cos_lat,
            px_per_deg_lat: scale,
            offset_x,
            offset_y,
        }
    }

    #[inline]
    fn project(&self, lat: f64, lng: f64) -> (f64, f64) {
        let x = self.offset_x + (lng - self.min_lng) * self.px_per_deg_lng;
        let y = self.offset_y + (self.max_lat - lat) * self.px_per_deg_lat;
        (x, y)
    }

    fn meters_per_pixel(&self, bounds: GeoBounds) -> f64 {
        let mid_lat = 0.5 * (bounds.min_lat + bounds.max_lat);
        let span_lng = (bounds.max_lng - bounds.min_lng).max(0.004);
        let dist_m = haversine_meters(mid_lat, bounds.min_lng, mid_lat, bounds.min_lng + span_lng);
        let px_span = (span_lng * self.px_per_deg_lng).max(1.0);
        (dist_m / px_span).max(0.5)
    }
}

struct Canvas {
    w: usize,
    h: usize,
    pixels: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize, bg: [u8; 4]) -> Self {
        let mut pixels = vec![0u8; w * h * 4];
        for chunk in pixels.as_chunks_mut::<4>().0 {
            chunk.copy_from_slice(&bg);
        }
        Self { w, h, pixels }
    }

    #[inline]
    fn blend_px(&mut self, x: isize, y: isize, color: [u8; 3], alpha: f64) {
        if x < 0 || y < 0 || (x as usize) >= self.w || (y as usize) >= self.h || alpha <= 0.002 {
            return;
        }
        let a = alpha.min(1.0);
        let inv = 1.0 - a;
        let idx = ((y as usize) * self.w + (x as usize)) * 4;
        self.pixels[idx] = (self.pixels[idx] as f64 * inv + color[0] as f64 * a).round().clamp(0.0, 255.0) as u8;
        self.pixels[idx + 1] = (self.pixels[idx + 1] as f64 * inv + color[1] as f64 * a).round().clamp(0.0, 255.0) as u8;
        self.pixels[idx + 2] = (self.pixels[idx + 2] as f64 * inv + color[2] as f64 * a).round().clamp(0.0, 255.0) as u8;
        self.pixels[idx + 3] = 255;
    }

    fn fill_rect(&mut self, x0: usize, y0: usize, x1: usize, y1: usize, color: [u8; 3], alpha: f64) {
        let sx = x0.min(self.w);
        let ex = x1.min(self.w);
        let sy = y0.min(self.h);
        let ey = y1.min(self.h);
        for y in sy..ey {
            for x in sx..ex {
                self.blend_px(x as isize, y as isize, color, alpha);
            }
        }
    }

    fn stroke_rect(&mut self, x0: usize, y0: usize, x1: usize, y1: usize, color: [u8; 3], alpha: f64) {
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        for x in x0..x1 {
            self.blend_px(x as isize, y0 as isize, color, alpha);
            self.blend_px(x as isize, (y1 - 1) as isize, color, alpha);
        }
        for y in y0..y1 {
            self.blend_px(x0 as isize, y as isize, color, alpha);
            self.blend_px((x1 - 1) as isize, y as isize, color, alpha);
        }
    }

    fn fill_circle_aa(&mut self, cx: f64, cy: f64, radius: f64, color: [u8; 3], alpha: f64) {
        let min_x = (cx - radius - 1.5).floor().max(0.0) as isize;
        let max_x = (cx + radius + 1.5).ceil().min((self.w - 1) as f64) as isize;
        let min_y = (cy - radius - 1.5).floor().max(0.0) as isize;
        let max_y = (cy + radius + 1.5).ceil().min((self.h - 1) as f64) as isize;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let d = ((x as f64 - cx).powi(2) + (y as f64 - cy).powi(2)).sqrt();
                let cov = (radius + 0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_px(x, y, color, alpha * cov);
                }
            }
        }
    }

    fn draw_segment_aa(
        &mut self,
        p0: (f64, f64),
        p1: (f64, f64),
        half_width: f64,
        color: [u8; 3],
        alpha: f64,
        clip: (usize, usize, usize, usize),
    ) {
        let (x0, y0) = p0;
        let (x1, y1) = p1;
        let (cx0, cy0, cx1, cy1) = clip;
        let pad = half_width + 1.5;
        let min_x = x0.min(x1).sub(pad).floor().max(cx0 as f64) as isize;
        let max_x = x0.max(x1).add(pad).ceil().min((cx1 - 1) as f64) as isize;
        let min_y = y0.min(y1).sub(pad).floor().max(cy0 as f64) as isize;
        let max_y = y0.max(y1).add(pad).ceil().min((cy1 - 1) as f64) as isize;

        let dx = x1 - x0;
        let dy = y1 - y0;
        let len_sq = dx * dx + dy * dy;

        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let px = x as f64;
                let py = y as f64;
                let dist = if len_sq < 1e-9 {
                    ((px - x0).powi(2) + (py - y0).powi(2)).sqrt()
                } else {
                    let t = (((px - x0) * dx + (py - y0) * dy) / len_sq).clamp(0.0, 1.0);
                    let proj_x = x0 + t * dx;
                    let proj_y = y0 + t * dy;
                    ((px - proj_x).powi(2) + (py - proj_y).powi(2)).sqrt()
                };
                let cov = (half_width + 0.6 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_px(x, y, color, alpha * cov);
                }
            }
        }
    }

    fn fill_polygon_rings_even_odd(
        &mut self,
        rings: &[Vec<(f64, f64)>],
        color: [u8; 3],
        alpha: f64,
        clip: (usize, usize, usize, usize),
    ) {
        let (cx0, cy0, cx1, cy1) = clip;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for ring in rings {
            for &(_, y) in ring {
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
        if !min_y.is_finite() || !max_y.is_finite() {
            return;
        }
        let y_start = (min_y.floor() as isize).max(cy0 as isize);
        let y_end = (max_y.ceil() as isize).min((cy1 - 1) as isize);

        let mut intersections: Vec<f64> = Vec::new();
        for y_i in y_start..=y_end {
            let y = y_i as f64 + 0.5;
            intersections.clear();
            for ring in rings {
                if ring.len() < 3 {
                    continue;
                }
                let mut prev = ring[ring.len() - 1];
                for &curr in ring {
                    let (x0, y0) = prev;
                    let (x1, y1) = curr;
                    if (y0 <= y && y1 > y) || (y1 <= y && y0 > y) {
                        let x_hit = x0 + (y - y0) * (x1 - x0) / (y1 - y0);
                        intersections.push(x_hit);
                    }
                    prev = curr;
                }
            }
            if intersections.len() < 2 {
                continue;
            }
            intersections.sort_by(|a, b| a.total_cmp(b));
            for span in intersections.as_chunks::<2>().0 {
                let x_a = span[0].ceil().max(cx0 as f64) as isize;
                let x_b = span[1].floor().min((cx1 - 1) as f64) as isize;
                for x_i in x_a..=x_b {
                    self.blend_px(x_i, y_i, color, alpha);
                }
            }
        }
    }
}

trait FloatBoundsOps {
    fn add(self, v: f64) -> f64;
    fn sub(self, v: f64) -> f64;
}

impl FloatBoundsOps for f64 {
    fn add(self, v: f64) -> f64 {
        self + v
    }
    fn sub(self, v: f64) -> f64 {
        self - v
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        'a' => [0b00000, 0b00000, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111],
        'b' => [0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b11110],
        'c' => [0b00000, 0b00000, 0b01110, 0b10001, 0b10000, 0b10001, 0b01110],
        'd' => [0b00001, 0b00001, 0b01111, 0b10001, 0b10001, 0b10001, 0b01111],
        'e' => [0b00000, 0b00000, 0b01110, 0b10001, 0b11111, 0b10000, 0b01110],
        'f' => [0b00110, 0b01001, 0b01000, 0b11100, 0b01000, 0b01000, 0b01000],
        'g' => [0b00000, 0b01111, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        'h' => [0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b10001],
        'i' => [0b00100, 0b00000, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110],
        'j' => [0b00010, 0b00000, 0b00110, 0b00010, 0b00010, 0b10010, 0b01100],
        'k' => [0b10000, 0b10000, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010],
        'l' => [0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'm' => [0b00000, 0b00000, 0b11010, 0b10101, 0b10101, 0b10001, 0b10001],
        'n' => [0b00000, 0b00000, 0b11110, 0b10001, 0b10001, 0b10001, 0b10001],
        'o' => [0b00000, 0b00000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110],
        'p' => [0b00000, 0b00000, 0b11110, 0b10001, 0b11110, 0b10000, 0b10000],
        'q' => [0b00000, 0b00000, 0b01111, 0b10001, 0b01111, 0b00001, 0b00001],
        'r' => [0b00000, 0b00000, 0b10110, 0b11001, 0b10000, 0b10000, 0b10000],
        's' => [0b00000, 0b00000, 0b01111, 0b10000, 0b01110, 0b00001, 0b11110],
        't' => [0b01000, 0b01000, 0b11100, 0b01000, 0b01000, 0b01001, 0b00110],
        'u' => [0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b10011, 0b01101],
        'v' => [0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'w' => [0b00000, 0b00000, 0b10001, 0b10001, 0b10101, 0b10101, 0b01010],
        'x' => [0b00000, 0b00000, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001],
        'y' => [0b00000, 0b00000, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110],
        'z' => [0b00000, 0b00000, 0b11111, 0b00010, 0b00100, 0b01000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        'Á' => [0b00100, 0b01110, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'É' => [0b00100, 0b11111, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'Í' => [0b00010, 0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'Ó' => [0b00100, 0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'Ú' => [0b00100, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'Ñ' => [0b01110, 0b00000, 0b10001, 0b11001, 0b10101, 0b10011, 0b10001],
        'á' => [0b00100, 0b01000, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111],
        'é' => [0b00100, 0b01000, 0b01110, 0b10001, 0b11111, 0b10000, 0b01110],
        'í' => [0b00010, 0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110],
        'ó' => [0b00100, 0b01000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110],
        'ú' => [0b00100, 0b01000, 0b10001, 0b10001, 0b10001, 0b10011, 0b01101],
        'ñ' => [0b01110, 0b00000, 0b11110, 0b10001, 0b10001, 0b10001, 0b10001],
        '-' | '—' | '–' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '·' | '•' => [0b00000, 0b00000, 0b00000, 0b00100, 0b00000, 0b00000, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100],
        ',' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b01000],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        '>' => [0b10000, 0b01000, 0b00100, 0b00010, 0b00100, 0b01000, 0b10000],
        '<' => [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        _ => [0b00000; 7],
    }
}

fn text_width_px(text: &str, scale: usize) -> usize {
    let chars = text.chars().count();
    if chars == 0 {
        0
    } else {
        chars * 6 * scale - scale
    }
}

fn draw_text(canvas: &mut Canvas, x: isize, y: isize, text: &str, scale: usize, color: [u8; 3], alpha: f64) {
    let mut cx = x;
    for ch in text.chars() {
        let rows = glyph_5x7(ch);
        for (ry, bits) in rows.iter().enumerate() {
            for rx in 0..5usize {
                if (bits >> (4 - rx)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            canvas.blend_px(
                                cx + (rx * scale + sx) as isize,
                                y + (ry * scale + sy) as isize,
                                color,
                                alpha,
                            );
                        }
                    }
                }
            }
        }
        cx += (6 * scale) as isize;
    }
}

fn heat_lut_rgba(t: f64) -> ([u8; 3], f64) {
    let v = t.clamp(0.0, 1.0);
    if v <= 0.015 {
        return ([0, 0, 0], 0.0);
    }
    let stops: &[(f64, [u8; 3], f64)] = &[
        (0.00, [14, 165, 233], 0.00),
        (0.22, [14, 165, 233], 0.50),
        (0.46, [16, 185, 129], 0.68),
        (0.70, [245, 158, 11], 0.78),
        (0.90, [239, 68, 68], 0.86),
        (1.00, [185, 28, 28], 0.90),
    ];
    for win in stops.windows(2) {
        let (t0, c0, a0) = win[0];
        let (t1, c1, a1) = win[1];
        if v <= t1 {
            let f = ((v - t0) / (t1 - t0).max(1e-6)).clamp(0.0, 1.0);
            let r = (c0[0] as f64 + (c1[0] as f64 - c0[0] as f64) * f).round() as u8;
            let g = (c0[1] as f64 + (c1[1] as f64 - c0[1] as f64) * f).round() as u8;
            let b = (c0[2] as f64 + (c1[2] as f64 - c0[2] as f64) * f).round() as u8;
            let a = a0 + (a1 - a0) * f;
            return ([r, g, b], a);
        }
    }
    ([185, 28, 28], 0.90)
}

fn haversine_meters(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    let r = 6_371_000.0;
    let dlat = (lat2 - lat1).to_radians();
    let dlng = (lng2 - lng1).to_radians();
    let a = (dlat * 0.5).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (dlng * 0.5).sin().powi(2);
    2.0 * r * a.sqrt().min(1.0).asin()
}

fn polygon_centroid(ring: &[(f64, f64)]) -> (f64, f64) {
    if ring.is_empty() {
        return (0.0, 0.0);
    }
    let mut sum_x = 0.0;
    let mut sum_y = 0.0;
    for &(x, y) in ring {
        sum_x += x;
        sum_y += y;
    }
    let n = ring.len() as f64;
    (sum_x / n, sum_y / n)
}

fn encode_png_rgba(w: usize, h: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut raw_scanlines = Vec::with_capacity(h * (1 + w * 4));
    for y in 0..h {
        raw_scanlines.push(0u8); // filter type 0 (None)
        let row_start = y * w * 4;
        raw_scanlines.extend_from_slice(&rgba[row_start..row_start + w * 4]);
    }

    let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(&raw_scanlines)
        .map_err(|e| format!("png zlib write: {e}"))?;
    let idat_payload = enc.finish().map_err(|e| format!("png zlib finish: {e}"))?;

    let mut out = Vec::with_capacity(64 + idat_payload.len());
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // color type 6 = RGBA
    ihdr.push(0); // compression method
    ihdr.push(0); // filter method
    ihdr.push(0); // interlace method

    write_png_chunk(&mut out, b"IHDR", &ihdr);
    write_png_chunk(&mut out, b"IDAT", &idat_payload);
    write_png_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

fn write_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let mut crc = Crc32Hasher::new();
    crc.update(tag);
    crc.update(data);
    out.extend_from_slice(&crc.finalize().to_be_bytes());
}

fn rects_overlap(a: (isize, isize, isize, isize), b: (isize, isize, isize, isize)) -> bool {
    !(a.2 < b.0 || a.0 > b.2 || a.3 < b.1 || a.1 > b.3)
}

/// Genera una imagen PNG de mapa de calor sobre los sectores delineados en cobertura.
/// Retorna `None` cuando no existen polígonos delineados o no hay OTs geolocalizadas para graficar.
pub fn render_coverage_heatmap_png(input: &HeatmapRenderInput) -> Option<Vec<u8>> {
    let sectors = parse_sectors(&input.sectors);
    if sectors.is_empty() {
        return None;
    }

    let valid_points: Vec<&HeatPointInput> = input
        .points
        .iter()
        .filter(|p| {
            p.weight > 0
                && p.lat.is_finite()
                && p.lng.is_finite()
                && (-90.0..=90.0).contains(&p.lat)
                && (-180.0..=180.0).contains(&p.lng)
        })
        .collect();
    if valid_points.is_empty() {
        return None;
    }

    // Calcular caja geográfica estrictamente alrededor de la cobertura delineada,
    // incluyendo pines cercanos sin dejar que un geocoding atípico distorsione el encuadre.
    let mut cov_bounds = GeoBounds::empty();
    for s in &sectors {
        for p in &s.polygons {
            for &(lat, lng) in &p.outer {
                cov_bounds.extend(lat, lng);
            }
        }
    }
    if !cov_bounds.is_valid() {
        return None;
    }

    let span_lat = (cov_bounds.max_lat - cov_bounds.min_lat).max(0.01);
    let span_lng = (cov_bounds.max_lng - cov_bounds.min_lng).max(0.01);
    let mut view_bounds = cov_bounds;
    for pt in &valid_points {
        let near_lat = pt.lat >= cov_bounds.min_lat - span_lat * 0.35
            && pt.lat <= cov_bounds.max_lat + span_lat * 0.35;
        let near_lng = pt.lng >= cov_bounds.min_lng - span_lng * 0.35
            && pt.lng <= cov_bounds.max_lng + span_lng * 0.35;
        if near_lat && near_lng {
            view_bounds.extend(pt.lat, pt.lng);
        }
    }

    let proj = GeoProjector::from_bounds(view_bounds, PLOT_X0, PLOT_Y0, PLOT_W, PLOT_H);
    let mut canvas = Canvas::new(IMG_W, IMG_H, [0xFF, 0xFF, 0xFF, 0xFF]);

    // Cabecera ejecutiva Navy
    canvas.fill_rect(0, 0, IMG_W, HEADER_H, [0x0F, 0x29, 0x42], 1.0);
    canvas.fill_rect(0, HEADER_H - 3, IMG_W, HEADER_H, [0x02, 0x84, 0xC7], 1.0);
    draw_text(&mut canvas, 24, 15, &input.title, 2, [0xFF, 0xFF, 0xFF], 1.0);
    draw_text(&mut canvas, 24, 42, &input.subtitle, 1, [0xE2, 0xE8, 0xF0], 0.95);

    // Fondo cartográfico del área de cobertura + retícula sutil
    canvas.fill_rect(PLOT_X0, PLOT_Y0, PLOT_X1, PLOT_Y1, [0xF8, 0xFA, 0xFC], 1.0);
    for step in 1..6usize {
        let gx = PLOT_X0 + (PLOT_W * step) / 6;
        let gy = PLOT_Y0 + (PLOT_H * step) / 6;
        for y in PLOT_Y0..PLOT_Y1 {
            canvas.blend_px(gx as isize, y as isize, [0xE2, 0xE8, 0xF0], 0.85);
        }
        for x in PLOT_X0..PLOT_X1 {
            canvas.blend_px(x as isize, gy as isize, [0xE2, 0xE8, 0xF0], 0.85);
        }
    }

    let clip = (PLOT_X0, PLOT_Y0, PLOT_X1, PLOT_Y1);

    // Capa 1: Polígonos de cobertura delineados (sectores)
    let mut sector_label_spots: Vec<(String, f64, f64, [u8; 3])> = Vec::new();
    for s in &sectors {
        let mut best_area_proxy = -1.0f64;
        let mut best_center = None;
        let fill_alpha = (s.fill_opacity * 0.34).clamp(0.08, 0.22);
        let border_rgb = [
            ((s.rgb[0] as f64) * 0.68).round() as u8,
            ((s.rgb[1] as f64) * 0.68).round() as u8,
            ((s.rgb[2] as f64) * 0.68).round() as u8,
        ];

        for poly in &s.polygons {
            let mut rings_px: Vec<Vec<(f64, f64)>> = Vec::with_capacity(1 + poly.holes.len());
            let outer_px: Vec<(f64, f64)> = poly
                .outer
                .iter()
                .map(|&(lat, lng)| proj.project(lat, lng))
                .collect();

            let (mut min_x, mut max_x, mut min_y, mut max_y) =
                (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
            for &(x, y) in &outer_px {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
            let box_area = ((max_x - min_x).max(0.0)) * ((max_y - min_y).max(0.0));
            if box_area > best_area_proxy {
                best_area_proxy = box_area;
                best_center = Some(polygon_centroid(&outer_px));
            }

            rings_px.push(outer_px);
            for hole in &poly.holes {
                rings_px.push(
                    hole.iter()
                        .map(|&(lat, lng)| proj.project(lat, lng))
                        .collect(),
                );
            }

            canvas.fill_polygon_rings_even_odd(&rings_px, s.rgb, fill_alpha, clip);

            for ring in &rings_px {
                if ring.len() < 2 {
                    continue;
                }
                for w in ring.windows(2) {
                    canvas.draw_segment_aa(w[0], w[1], 1.15, border_rgb, 0.88, clip);
                }
                let first = ring[0];
                let last = ring[ring.len() - 1];
                if (first.0 - last.0).abs() > 0.5 || (first.1 - last.1).abs() > 0.5 {
                    canvas.draw_segment_aa(last, first, 1.15, border_rgb, 0.88, clip);
                }
            }
        }

        if let Some((cx, cy)) = best_center
            && best_area_proxy > 900.0
            && !s.name.is_empty()
        {
            sector_label_spots.push((s.name.clone(), cx, cy, border_rgb));
        }
    }

    // Capa 2: Mapa de calor KDE continuo ponderado por densidad de OTs
    let max_weight = valid_points.iter().map(|p| p.weight).max().unwrap_or(1).max(1) as f64;
    let projected_pts: Vec<(&HeatPointInput, f64, f64, f64)> = valid_points
        .iter()
        .filter_map(|p| {
            let (px, py) = proj.project(p.lat, p.lng);
            if px < (PLOT_X0 as f64 - 80.0)
                || px > (PLOT_X1 as f64 + 80.0)
                || py < (PLOT_Y0 as f64 - 80.0)
                || py > (PLOT_Y1 as f64 + 80.0)
            {
                return None;
            }
            let norm = (p.weight as f64 / max_weight).sqrt();
            let strength = 0.22 + norm * 0.88;
            Some((*p, px, py, strength))
        })
        .collect();

    if projected_pts.is_empty() {
        return None;
    }

    let kernel_radius: f64 = if projected_pts.len() <= 12 { 76.0 } else { 58.0 };
    let r_sq = kernel_radius * kernel_radius;
    let mut heat_grid = vec![0.0f64; PLOT_W * PLOT_H];

    for &(_, cx, cy, strength) in &projected_pts {
        let min_gx = ((cx - kernel_radius).floor() as isize).max(PLOT_X0 as isize) as usize;
        let max_gx = ((cx + kernel_radius).ceil() as isize).min((PLOT_X1 - 1) as isize) as usize;
        let min_gy = ((cy - kernel_radius).floor() as isize).max(PLOT_Y0 as isize) as usize;
        let max_gy = ((cy + kernel_radius).ceil() as isize).min((PLOT_Y1 - 1) as isize) as usize;

        for y in min_gy..=max_gy {
            let dy = y as f64 - cy;
            let dy2 = dy * dy;
            let row_off = (y - PLOT_Y0) * PLOT_W;
            for x in min_gx..=max_gx {
                let dx = x as f64 - cx;
                let d2 = dx * dx + dy2;
                if d2 < r_sq {
                    let u = 1.0 - (d2 / r_sq);
                    // Núcleo cuadrático cúbico suave sin bordes duros
                    let k = u * u * u;
                    heat_grid[row_off + (x - PLOT_X0)] += strength * k;
                }
            }
        }
    }

    let max_accum = heat_grid
        .iter()
        .copied()
        .fold(0.0f64, f64::max)
        .max(0.85);
    for gy in 0..PLOT_H {
        let row_off = gy * PLOT_W;
        let py = (PLOT_Y0 + gy) as isize;
        for gx in 0..PLOT_W {
            let accum = heat_grid[row_off + gx];
            if accum <= 0.015 {
                continue;
            }
            let intensity = (accum / max_accum).powf(0.82).clamp(0.0, 1.0);
            let (rgb, alpha) = heat_lut_rgba(intensity);
            if alpha > 0.01 {
                canvas.blend_px((PLOT_X0 + gx) as isize, py, rgb, alpha);
            }
        }
    }

    // Capa 3: Marcadores de colonias activas + etiquetas sin colisión (Top hotspots y sectores)
    for &(_, px, py, _) in &projected_pts {
        canvas.fill_circle_aa(px, py, 4.2, [0xFF, 0xFF, 0xFF], 0.95);
        canvas.fill_circle_aa(px, py, 2.6, [0x0F, 0x29, 0x42], 0.92);
    }

    let mut ranked_pts = projected_pts;
    ranked_pts.sort_by(|a, b| {
        b.0.weight
            .cmp(&a.0.weight)
            .then_with(|| a.0.colonia_name.cmp(&b.0.colonia_name))
    });

    let mut placed_boxes: Vec<(isize, isize, isize, isize)> = Vec::new();

    for (pt, px, py, _) in ranked_pts.into_iter().take(6) {
        let short_name: String = pt.colonia_name.chars().take(20).collect();
        let label = format!("{} ({})", short_name, pt.weight);
        let tw = text_width_px(&label, 1) as isize;
        let bw = tw + 10;
        let bh = 13isize;
        let lx = (px.round() as isize + 8)
            .min(PLOT_X1 as isize - bw - 6)
            .max(PLOT_X0 as isize + 6);
        let ly = (py.round() as isize - 16)
            .max(PLOT_Y0 as isize + 6)
            .min(PLOT_Y1 as isize - bh - 6);
        let box_rect = (lx - 2, ly - 2, lx + bw + 2, ly + bh + 2);
        if placed_boxes.iter().any(|&b| rects_overlap(b, box_rect)) {
            continue;
        }
        placed_boxes.push(box_rect);
        canvas.fill_rect(
            lx as usize,
            ly as usize,
            (lx + bw) as usize,
            (ly + bh) as usize,
            [0x0F, 0x29, 0x42],
            0.86,
        );
        draw_text(&mut canvas, lx + 5, ly + 3, &label, 1, [0xFF, 0xFF, 0xFF], 1.0);
    }

    for (sname, cx, cy, srgb) in sector_label_spots.into_iter().take(12) {
        let short_sec: String = sname.chars().take(16).collect();
        let tw = text_width_px(&short_sec, 1) as isize;
        let bw = tw + 8;
        let bh = 12isize;
        let lx = (cx.round() as isize - bw / 2)
            .max(PLOT_X0 as isize + 6)
            .min(PLOT_X1 as isize - bw - 6);
        let ly = (cy.round() as isize - bh / 2)
            .max(PLOT_Y0 as isize + 6)
            .min(PLOT_Y1 as isize - bh - 6);
        let box_rect = (lx - 2, ly - 2, lx + bw + 2, ly + bh + 2);
        if placed_boxes.iter().any(|&b| rects_overlap(b, box_rect)) {
            continue;
        }
        placed_boxes.push(box_rect);
        canvas.fill_rect(
            lx as usize,
            ly as usize,
            (lx + bw) as usize,
            (ly + bh) as usize,
            [0xFF, 0xFF, 0xFF],
            0.82,
        );
        canvas.stroke_rect(
            lx as usize,
            ly as usize,
            (lx + bw) as usize,
            (ly + bh) as usize,
            srgb,
            0.75,
        );
        draw_text(&mut canvas, lx + 4, ly + 3, &short_sec, 1, [0x1E, 0x29, 0x3B], 0.92);
    }

    // Borde del área cartográfica
    canvas.stroke_rect(PLOT_X0, PLOT_Y0, PLOT_X1, PLOT_Y1, [0xCB, 0xD5, 0xE1], 1.0);

    // Rosa náutica compacta (esquina superior derecha del mapa)
    let nx = PLOT_X1 - 28;
    let ny = PLOT_Y0 + 28;
    canvas.fill_circle_aa(nx as f64, ny as f64, 15.0, [0xFF, 0xFF, 0xFF], 0.90);
    canvas.draw_segment_aa(
        (nx as f64, (ny + 7) as f64),
        (nx as f64, (ny - 9) as f64),
        1.0,
        [0x0F, 0x29, 0x42],
        0.95,
        clip,
    );
    canvas.draw_segment_aa(
        (nx as f64, (ny - 9) as f64),
        ((nx - 4) as f64, (ny - 3) as f64),
        0.9,
        [0x0F, 0x29, 0x42],
        0.95,
        clip,
    );
    canvas.draw_segment_aa(
        (nx as f64, (ny - 9) as f64),
        ((nx + 4) as f64, (ny - 3) as f64),
        0.9,
        [0x0F, 0x29, 0x42],
        0.95,
        clip,
    );
    draw_text(&mut canvas, nx as isize - 2, ny as isize + 9, "N", 1, [0x0F, 0x29, 0x42], 1.0);

    // Barra de escala geográfica (esquina inferior derecha)
    let m_per_px = proj.meters_per_pixel(view_bounds);
    let target_m = m_per_px * 120.0;
    let scale_steps_m = [200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0, 50_000.0];
    let nice_m = scale_steps_m
        .iter()
        .copied()
        .find(|&s| s >= target_m * 0.65)
        .unwrap_or(10_000.0);
    let bar_px = (nice_m / m_per_px).round().clamp(45.0, 170.0) as usize;
    let scale_label = if nice_m >= 1000.0 {
        format!("{} km", (nice_m / 1000.0) as i64)
    } else {
        format!("{} m", nice_m as i64)
    };
    let bx1 = PLOT_X1 - 14;
    let bx0 = bx1.saturating_sub(bar_px);
    let by = PLOT_Y1 - 16;
    canvas.fill_rect(bx0.saturating_sub(6), by.saturating_sub(14), bx1 + 6, by + 6, [0xFF, 0xFF, 0xFF], 0.88);
    canvas.fill_rect(bx0, by, bx1, by + 3, [0x0F, 0x29, 0x42], 0.95);
    canvas.fill_rect(bx0, by.saturating_sub(3), bx0 + 2, by + 3, [0x0F, 0x29, 0x42], 0.95);
    canvas.fill_rect(bx1.saturating_sub(2), by.saturating_sub(3), bx1, by + 3, [0x0F, 0x29, 0x42], 0.95);
    draw_text(&mut canvas, bx0 as isize, by as isize - 11, &scale_label, 1, [0x0F, 0x29, 0x42], 0.95);

    // Pie con leyenda térmica y contexto
    let leg_y = PLOT_Y1 + 14;
    draw_text(&mut canvas, 24, leg_y as isize + 4, "Densidad:", 1, [0x33, 0x41, 0x55], 1.0);
    let bar_x = 92usize;
    let bar_w = 180usize;
    for dx in 0..bar_w {
        let t = (dx as f64) / (bar_w as f64);
        let (rgb, _) = heat_lut_rgba(0.15 + t * 0.85);
        for dy in 0..10usize {
            canvas.blend_px((bar_x + dx) as isize, (leg_y + 2 + dy) as isize, rgb, 0.95);
        }
    }
    canvas.stroke_rect(bar_x, leg_y + 2, bar_x + bar_w, leg_y + 12, [0x94, 0xA3, 0xB8], 0.9);
    draw_text(&mut canvas, bar_x as isize, leg_y as isize + 17, "Baja", 1, [0x47, 0x55, 0x69], 1.0);
    draw_text(&mut canvas, (bar_x + bar_w / 2 - 14) as isize, leg_y as isize + 17, "Media", 1, [0x47, 0x55, 0x69], 1.0);
    draw_text(&mut canvas, (bar_x + bar_w - 40) as isize, leg_y as isize + 17, "Crítica", 1, [0xB9, 0x1C, 0x1C], 1.0);

    let note_w = text_width_px(&input.footer_note, 1);
    let note_x = (PLOT_X1 as isize - note_w as isize).max(bar_x as isize + bar_w as isize + 24);
    draw_text(&mut canvas, note_x, leg_y as isize + 6, &input.footer_note, 1, [0x47, 0x55, 0x69], 1.0);

    encode_png_rgba(IMG_W, IMG_H, &canvas.pixels).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_sector() -> SectorPolygonInput {
        SectorPolygonInput {
            name: "SECTOR CENTRO".to_string(),
            color_hex: "#0284C7".to_string(),
            fill_opacity: 0.35,
            polygon_geojson: Some(json!({
                "type": "Polygon",
                "coordinates": [[
                    [-88.05, 15.48],
                    [-88.00, 15.48],
                    [-88.00, 15.53],
                    [-88.05, 15.53],
                    [-88.05, 15.48]
                ]]
            })),
        }
    }

    #[test]
    fn skips_heatmap_when_no_delineated_coverage_or_no_points() {
        // Caso 1: sin polígonos delineados aunque existan pines
        let empty_cov = render_coverage_heatmap_png(&HeatmapRenderInput {
            title: "MAPA DE CALOR - INSTALACIONES".to_string(),
            subtitle: "Sin cobertura".to_string(),
            footer_note: "Periodo".to_string(),
            sectors: vec![],
            points: vec![HeatPointInput {
                colonia_name: "Colonia Centro".to_string(),
                lat: 15.505,
                lng: -88.025,
                weight: 12,
            }],
        });
        assert!(empty_cov.is_none(), "no debe generar imagen si no hay nada delineado");

        // Caso 2: hay cobertura delineada pero 0 OTs geolocalizadas en la categoría
        let no_orders = render_coverage_heatmap_png(&HeatmapRenderInput {
            title: "MAPA DE CALOR - REPARACIONES".to_string(),
            subtitle: "0 OTs".to_string(),
            footer_note: "Periodo".to_string(),
            sectors: vec![sample_sector()],
            points: vec![],
        });
        assert!(no_orders.is_none(), "no debe generar imagen si la categoría no tiene OTs geolocalizadas");
    }

    #[test]
    fn renders_valid_png_when_coverage_and_points_exist() {
        let bytes = render_coverage_heatmap_png(&HeatmapRenderInput {
            title: "MAPA DE CALOR — INSTALACIONES".to_string(),
            subtitle: "35 OTs geolocalizadas · 2 colonias · 1 sector".to_string(),
            footer_note: "Cobertura plasmada · Mes 2026-12".to_string(),
            sectors: vec![sample_sector()],
            points: vec![
                HeatPointInput {
                    colonia_name: "Colonia Trejo".to_string(),
                    lat: 15.501,
                    lng: -88.031,
                    weight: 25,
                },
                HeatPointInput {
                    colonia_name: "Colonia Jardines".to_string(),
                    lat: 15.515,
                    lng: -88.018,
                    weight: 10,
                },
            ],
        })
        .expect("debe renderizar PNG válido cuando hay cobertura y puntos");

        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        assert_eq!(w, IMG_W as u32);
        assert_eq!(h, IMG_H as u32);
        assert!(bytes.ends_with(b"IEND\xaeB`\x82"));
    }
}
