use roxmltree::{Document, Node};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Cursor, Read};

#[derive(Debug, Clone)]
pub struct ParsedKmlSector {
    pub name: String,
    pub description: Option<String>,
    pub color_hex: String,
    pub fill_opacity: f64,
    pub polygon_geojson: Value,
}

#[derive(Debug, Clone)]
struct KmlStyleInfo {
    color_hex: Option<String>,
    fill_opacity: Option<f64>,
}

const MAX_KMZ_UNCOMPRESSED_BYTES: u64 = 20 * 1024 * 1024;
const MAX_KMZ_ENTRIES: usize = 500;
const MAX_KML_TEXT_BYTES: usize = 25 * 1024 * 1024;
const MAX_KML_PLACEMARKS: usize = 5_000;

/// Extrae texto XML KML desde bytes crudos (.kml o .kmz comprimido en ZIP).
pub fn extract_kml_text(bytes: &[u8], filename: &str) -> Result<String, String> {
    let lower_name = filename.to_lowercase();
    let is_zip_magic = bytes.len() >= 4 && &bytes[0..4] == b"PK\x03\x04";

    if lower_name.ends_with(".kmz") || is_zip_magic {
        let reader = Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(reader)
            .map_err(|e| format!("El archivo KMZ no es un paquete ZIP válido: {}", e))?;

        if archive.len() > MAX_KMZ_ENTRIES {
            return Err(format!(
                "El paquete KMZ excede el límite permitido de {} entradas.",
                MAX_KMZ_ENTRIES
            ));
        }

        // Priorizar doc.kml o el primer .kml encontrado dentro del KMZ
        let mut target_index: Option<usize> = None;
        for i in 0..archive.len() {
            let file = archive
                .by_index(i)
                .map_err(|e| format!("Error leyendo entrada KMZ: {}", e))?;
            let entry_name = file
                .name()
                .map_err(|e| format!("Nombre de entrada KMZ inválido: {}", e))?
                .to_lowercase();
            if entry_name == "doc.kml" {
                target_index = Some(i);
                break;
            }
            if entry_name.ends_with(".kml") && target_index.is_none() {
                target_index = Some(i);
            }
        }

        let idx = target_index.ok_or_else(|| {
            "No se encontró ningún archivo .kml dentro del paquete .kmz".to_string()
        })?;
        let kml_file = archive
            .by_index(idx)
            .map_err(|e| format!("No se pudo abrir .kml dentro del KMZ: {}", e))?;
        if kml_file.size() > MAX_KMZ_UNCOMPRESSED_BYTES {
            return Err(format!(
                "El archivo .kml dentro del KMZ excede el límite máximo descomprimido de {} MB.",
                MAX_KMZ_UNCOMPRESSED_BYTES / (1024 * 1024)
            ));
        }

        // Lectura acotada incluso si la cabecera ZIP miente sobre el tamaño real descomprimido
        let mut buf: Vec<u8> = Vec::new();
        kml_file
            .take(MAX_KMZ_UNCOMPRESSED_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("Error leyendo contenido XML del KMZ: {}", e))?;
        if (buf.len() as u64) > MAX_KMZ_UNCOMPRESSED_BYTES {
            return Err(format!(
                "El archivo .kml descomprimido excede el límite máximo de {} MB.",
                MAX_KMZ_UNCOMPRESSED_BYTES / (1024 * 1024)
            ));
        }
        String::from_utf8(buf)
            .map_err(|_| "El archivo KML dentro del KMZ no está codificado en UTF-8 válido".to_string())
    } else {
        if bytes.len() > MAX_KML_TEXT_BYTES {
            return Err(format!(
                "El archivo KML excede el límite máximo de {} MB.",
                MAX_KML_TEXT_BYTES / (1024 * 1024)
            ));
        }
        String::from_utf8(bytes.to_vec())
            .map_err(|_| "El archivo KML no está codificado en UTF-8 válido".to_string())
    }
}

fn kml_aabbggrr_to_hex_and_alpha(raw: &str) -> Option<(String, f64)> {
    let clean = raw.trim().trim_start_matches('#');
    if !clean.is_ascii() || !clean.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    if clean.len() == 8 {
        let aa = u8::from_str_radix(&clean[0..2], 16).ok()?;
        let bb = &clean[2..4];
        let gg = &clean[4..6];
        let rr = &clean[6..8];
        let hex = format!("#{}{}{}", rr, gg, bb).to_uppercase();
        let alpha = (f64::from(aa) / 255.0).clamp(0.15, 0.75);
        return Some((hex, (alpha * 100.0).round() / 100.0));
    } else if clean.len() == 6 {
        return Some((format!("#{}", clean.to_uppercase()), 0.35));
    }
    None
}

fn child_text(node: Node<'_, '_>, tag_name: &str) -> Option<String> {
    node.children()
        .find(|n| n.is_element() && n.tag_name().name() == tag_name)
        .and_then(|n| n.text())
        .map(|t| t.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn build_style_maps(doc: &Document<'_>) -> HashMap<String, KmlStyleInfo> {
    let mut direct_styles: HashMap<String, KmlStyleInfo> = HashMap::new();
    let mut style_maps: HashMap<String, String> = HashMap::new();

    for node in doc.descendants().filter(|n| n.is_element()) {
        match node.tag_name().name() {
            "Style" => {
                if let Some(id) = node.attribute("id") {
                    let mut poly_color: Option<(String, f64)> = None;
                    let mut line_color: Option<(String, f64)> = None;

                    for child in node.children().filter(|c| c.is_element()) {
                        if child.tag_name().name() == "PolyStyle" {
                            if let Some(c) = child_text(child, "color") {
                                poly_color = kml_aabbggrr_to_hex_and_alpha(&c);
                            }
                        } else if child.tag_name().name() == "LineStyle"
                            && let Some(c) = child_text(child, "color") {
                                line_color = kml_aabbggrr_to_hex_and_alpha(&c);
                            }
                    }

                    let chosen = poly_color.or(line_color);
                    direct_styles.insert(
                        format!("#{}", id.trim()),
                        KmlStyleInfo {
                            color_hex: chosen.as_ref().map(|x| x.0.clone()),
                            fill_opacity: chosen.map(|x| x.1),
                        },
                    );
                }
            }
            "StyleMap" => {
                if let Some(id) = node.attribute("id") {
                    let mut normal_url: Option<String> = None;
                    let mut first_url: Option<String> = None;
                    for pair in node
                        .children()
                        .filter(|c| c.is_element() && c.tag_name().name() == "Pair")
                    {
                        let key = child_text(pair, "key").unwrap_or_default();
                        let url = child_text(pair, "styleUrl");
                        if first_url.is_none() {
                            first_url = url.clone();
                        }
                        if key.eq_ignore_ascii_case("normal") {
                            normal_url = url;
                            break;
                        }
                    }
                    if let Some(target) = normal_url.or(first_url) {
                        style_maps.insert(format!("#{}", id.trim()), target);
                    }
                }
            }
            _ => {}
        }
    }

    for (map_id, target_style) in style_maps {
        if let Some(info) = direct_styles.get(&target_style).cloned() {
            direct_styles.insert(map_id, info);
        }
    }

    direct_styles
}

fn parse_coordinates_ring(coord_text: &str) -> Option<Vec<[f64; 2]>> {
    let mut ring: Vec<[f64; 2]> = Vec::new();
    for token in coord_text.split_whitespace() {
        let mut parts = token.split(',');
        let lng_str = parts.next()?.trim();
        let lat_str = parts.next()?.trim();
        let lng = lng_str.parse::<f64>().ok()?;
        let lat = lat_str.parse::<f64>().ok()?;
        if lat.is_finite() && lng.is_finite() {
            ring.push([lng, lat]);
        }
    }
    if ring.len() < 3 {
        return None;
    }
    if let (Some(first), Some(last)) = (ring.first().copied(), ring.last().copied())
        && ((first[0] - last[0]).abs() > 1e-9 || (first[1] - last[1]).abs() > 1e-9) {
            ring.push(first);
        }
    if ring.len() < 4 {
        return None;
    }
    Some(ring)
}

fn extract_linear_ring_coords(boundary_node: Node<'_, '_>) -> Option<Vec<[f64; 2]>> {
    boundary_node
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "coordinates")
        .and_then(|n| n.text())
        .and_then(parse_coordinates_ring)
}

fn parse_polygon_rings(polygon_node: Node<'_, '_>) -> Option<Vec<Vec<[f64; 2]>>> {
    let outer = polygon_node
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "outerBoundaryIs")
        .and_then(extract_linear_ring_coords)?;

    let mut rings = vec![outer];
    for inner in polygon_node
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "innerBoundaryIs")
    {
        if let Some(ring) = extract_linear_ring_coords(inner) {
            rings.push(ring);
        }
    }
    Some(rings)
}

fn extract_placemark_geojson(placemark: Node<'_, '_>) -> Option<Value> {
    let mut polygons: Vec<Vec<Vec<[f64; 2]>>> = Vec::new();

    for node in placemark.descendants().filter(|n| n.is_element()) {
        if node.tag_name().name() == "Polygon"
            && let Some(rings) = parse_polygon_rings(node) {
                polygons.push(rings);
            }
    }

    match polygons.len() {
        0 => None,
        1 => polygons.into_iter().next().map(|coords| {
            json!({
                "type": "Polygon",
                "coordinates": coords
            })
        }),
        _ => Some(json!({
            "type": "MultiPolygon",
            "coordinates": polygons
        })),
    }
}

/// Parsea todos los `<Placemark>` con geometría poligonal dentro de un XML KML.
pub fn parse_kml_sectors(kml_xml: &str) -> Result<Vec<ParsedKmlSector>, String> {
    if kml_xml.len() > MAX_KML_TEXT_BYTES {
        return Err(format!(
            "El contenido XML KML excede el límite máximo de {} MB.",
            MAX_KML_TEXT_BYTES / (1024 * 1024)
        ));
    }
    let cleaned_xml = kml_xml.trim_start_matches('\u{feff}');
    let doc = Document::parse(cleaned_xml)
        .map_err(|e| format!("Error de formato XML en el KML: {}", e))?;

    let styles = build_style_maps(&doc);
    let palette = [
        "#0080FF", "#10B981", "#F59E0B", "#EC4899", "#8B5CF6", "#06B6D4", "#EF4444", "#84CC16",
    ];
    let mut results: Vec<ParsedKmlSector> = Vec::new();

    for (idx, pm) in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "Placemark")
        .enumerate()
    {
        if results.len() >= MAX_KML_PLACEMARKS {
            return Err(format!(
                "El archivo KML excede el máximo de {} sectores poligonales por importación.",
                MAX_KML_PLACEMARKS
            ));
        }
        let Some(geom) = extract_placemark_geojson(pm) else {
            continue;
        };

        let raw_name = child_text(pm, "name").unwrap_or_else(|| format!("SECTOR-{}", idx + 1));
        let clean_name = raw_name.trim().to_uppercase();
        if clean_name.is_empty() {
            continue;
        }

        let description = child_text(pm, "description");
        let style_url = child_text(pm, "styleUrl").unwrap_or_default();
        let style_info = styles.get(&style_url);

        let fallback_color = palette[results.len() % palette.len()].to_string();
        let color_hex = style_info
            .and_then(|s| s.color_hex.clone())
            .unwrap_or(fallback_color);
        let fill_opacity = style_info.and_then(|s| s.fill_opacity).unwrap_or(0.35);

        results.push(ParsedKmlSector {
            name: clean_name,
            description,
            color_hex,
            fill_opacity,
            polygon_geojson: geom,
        });
    }

    Ok(results)
}

fn point_in_ring(lat: f64, lng: f64, ring: &[Value]) -> bool {
    let mut coords: Vec<(f64, f64)> = Vec::with_capacity(ring.len());
    for pt in ring {
        if let Some(arr) = pt.as_array()
            && arr.len() >= 2
                && let (Some(x), Some(y)) = (arr[0].as_f64(), arr[1].as_f64()) {
                    coords.push((x, y));
                }
    }
    if coords.len() < 3 {
        return false;
    }

    let mut inside = false;
    let mut j = coords.len() - 1;
    for i in 0..coords.len() {
        let (xi, yi) = coords[i];
        let (xj, yj) = coords[j];

        let intersects = ((yi > lat) != (yj > lat))
            && (lng < (xj - xi) * (lat - yi) / (yj - yi + f64::EPSILON) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn point_in_polygon_rings(lat: f64, lng: f64, rings: &[Value]) -> bool {
    let Some(outer) = rings.first().and_then(|v| v.as_array()) else {
        return false;
    };
    if !point_in_ring(lat, lng, outer) {
        return false;
    }
    for hole in rings.iter().skip(1) {
        if let Some(hole_coords) = hole.as_array()
            && point_in_ring(lat, lng, hole_coords) {
                return false;
            }
    }
    true
}

/// Evalúa mediante Ray-Casting si un punto `(lat, lng)` cae dentro de un GeoJSON Polygon o MultiPolygon.
pub fn point_in_geojson(lat: f64, lng: f64, geom: &Value) -> bool {
    let Some(gtype) = geom.get("type").and_then(|v| v.as_str()) else {
        return false;
    };
    let Some(coords) = geom.get("coordinates").and_then(|v| v.as_array()) else {
        return false;
    };

    match gtype {
        "Polygon" => point_in_polygon_rings(lat, lng, coords),
        "MultiPolygon" => coords.iter().any(|poly| {
            poly.as_array()
                .map(|rings| point_in_polygon_rings(lat, lng, rings))
                .unwrap_or(false)
        }),
        _ => false,
    }
}

/// Límite de concurrencia para descompresión y parseo XML de archivos KML/KMZ pesados.
fn kml_parse_semaphore() -> &'static std::sync::Arc<tokio::sync::Semaphore> {
    static SEM: std::sync::OnceLock<std::sync::Arc<tokio::sync::Semaphore>> =
        std::sync::OnceLock::new();
    SEM.get_or_init(|| {
        let permits = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 4))
            .unwrap_or(2);
        std::sync::Arc::new(tokio::sync::Semaphore::new(permits))
    })
}

/// Ejecuta la descompresión KML/KMZ y análisis geométrico en un pool bloqueante acotado
/// para proteger los hilos asíncronos de Tokio y evitar agotamiento de memoria bajo concurrencia.
pub async fn extract_and_parse_kml_blocking(
    bytes: Vec<u8>,
    filename: String,
) -> Result<Vec<ParsedKmlSector>, (axum::http::StatusCode, String)> {
    let permit = match tokio::time::timeout(
        std::time::Duration::from_secs(15),
        kml_parse_semaphore().clone().acquire_owned(),
    )
    .await
    {
        Ok(Ok(p)) => p,
        Ok(Err(_)) | Err(_) => {
            return Err((
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                "El servidor está procesando múltiples archivos geográficos. Intenta nuevamente en unos segundos.".to_string(),
            ));
        }
    };

    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let kml_xml = extract_kml_text(&bytes, &filename)
            .map_err(|e| (axum::http::StatusCode::BAD_REQUEST, e))?;
        parse_kml_sectors(&kml_xml)
            .map_err(|e| (axum::http::StatusCode::BAD_REQUEST, e))
    })
    .await
    .map_err(|e| crate::errors::internal_err("kml_spawn_blocking", e))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_kml_aabbggrr_colors() {
        let (hex, alpha) = kml_aabbggrr_to_hex_and_alpha("737f5500").unwrap();
        assert_eq!(hex, "#00557F");
        assert!((alpha - 0.45).abs() < 0.02);
    }

    #[test]
    fn parses_polygon_and_multigeometry_and_checks_pip() {
        let sample = r##"<?xml version="1.0" encoding="UTF-8"?>
        <kml xmlns="http://www.opengis.net/kml/2.2">
          <Document>
            <Style id="s1-normal"><PolyStyle><color>7300ff00</color></PolyStyle></Style>
            <StyleMap id="s1"><Pair><key>normal</key><styleUrl>#s1-normal</styleUrl></Pair></StyleMap>
            <Placemark>
              <name>SPS-S01</name>
              <styleUrl>#s1</styleUrl>
              <Polygon><outerBoundaryIs><LinearRing><coordinates>
                -88.00,15.50,0 -87.98,15.50,0 -87.98,15.52,0 -88.00,15.52,0 -88.00,15.50,0
              </coordinates></LinearRing></outerBoundaryIs></Polygon>
            </Placemark>
            <Placemark><name>Ruta sin título</name></Placemark>
          </Document>
        </kml>"##;

        let parsed = parse_kml_sectors(sample).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].name, "SPS-S01");
        assert_eq!(parsed[0].color_hex, "#00FF00");
        assert!(point_in_geojson(15.51, -87.99, &parsed[0].polygon_geojson));
        assert!(!point_in_geojson(15.60, -87.99, &parsed[0].polygon_geojson));
    }

    #[test]
    fn ignores_non_ascii_color_without_panicking() {
        // Reproduce AUD-SEC-02: cadena de 8 bytes con UTF-8 multibyte ('é' = 2 bytes)
        assert_eq!(kml_aabbggrr_to_hex_and_alpha("00aé123"), None);
    }

    #[test]
    fn rejects_oversized_kmz_decompression_bomb() {
        use std::io::Write;
        // Reproduce AUD-SEC-02: KMZ pequeño que descomprime > 20 MiB
        let big_kml = " ".repeat(21 * 1024 * 1024);
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            zw.start_file("doc.kml", opts).unwrap();
            zw.write_all(big_kml.as_bytes()).unwrap();
            zw.finish().unwrap();
        }
        let zip_bytes = buf.into_inner();
        let res = extract_kml_text(&zip_bytes, "bomb.kmz");
        assert!(res.is_err(), "Un KMZ mayor a 20 MiB descomprimidos debe rechazarse");
    }
}
