//! Web-Mercator map projection and map view construction.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{
    GeoPoint, MapModel, MapTileView, MapView, MissionItemView, TILE_SIZE, TileKey, TileRequest,
    TrailView,
};

const MAX_LATITUDE: f64 = 85.051_128_78;
const MIN_ZOOM: u8 = 1;
const MAX_ZOOM: u8 = 19;
const TRAIL_RENDER_POINTS: usize = 3000;
const MISSION_RENDER_POINTS: usize = 3000;

#[derive(Debug, Clone)]
pub struct MapTileLayout {
    pub key: TileKey,
    pub x: f64,
    pub y: f64,
}

#[must_use]
pub fn clamp_zoom(zoom: u8) -> u8 {
    zoom.clamp(MIN_ZOOM, MAX_ZOOM)
}

#[must_use]
pub fn world_size(zoom: u8) -> f64 {
    TILE_SIZE * f64::from(1_u32 << clamp_zoom(zoom))
}

#[must_use]
pub fn lat_lon_to_world(lat: f64, lon: f64, zoom: u8) -> (f64, f64) {
    let lat = lat.clamp(-MAX_LATITUDE, MAX_LATITUDE);
    let world = world_size(zoom);
    let x = (lon + 180.0) / 360.0 * world;
    let sin_lat = lat.to_radians().sin();
    let y = (0.5 - ((1.0 + sin_lat) / (1.0 - sin_lat)).ln() / (4.0 * std::f64::consts::PI)) * world;

    (x, y)
}

#[must_use]
pub fn world_to_lat_lon(x: f64, y: f64, zoom: u8) -> (f64, f64) {
    let world = world_size(zoom);
    let lon = (x / world).mul_add(360.0, -180.0);
    let lon = (lon + 180.0).rem_euclid(360.0) - 180.0;
    let n = std::f64::consts::PI - 2.0 * std::f64::consts::PI * y / world;
    let lat = n.sinh().atan().to_degrees();

    (lat, lon)
}

#[must_use]
pub fn project(
    point: GeoPoint,
    center_lat: f64,
    center_lon: f64,
    zoom: u8,
    width: f64,
    height: f64,
) -> (f64, f64) {
    let center = lat_lon_to_world(center_lat, center_lon, zoom);

    project_with_center(point, center, zoom, width, height)
}

#[must_use]
pub fn project_with_center(
    point: GeoPoint,
    center: (f64, f64),
    zoom: u8,
    width: f64,
    height: f64,
) -> (f64, f64) {
    let (center_x, center_y) = center;
    let (point_x, point_y) = lat_lon_to_world(point.lat, point.lon, zoom);
    let world = world_size(zoom);
    let mut dx = point_x - center_x;

    if dx > world / 2.0 {
        dx -= world;
    } else if dx < -world / 2.0 {
        dx += world;
    }

    (width / 2.0 + dx, height / 2.0 + point_y - center_y)
}

#[must_use]
pub fn pan_center(center_lat: f64, center_lon: f64, zoom: u8, dx: f64, dy: f64) -> (f64, f64) {
    let (cx, cy) = lat_lon_to_world(center_lat, center_lon, zoom);
    let (lat, lon) = world_to_lat_lon(cx - dx, cy - dy, zoom);

    (lat.clamp(-MAX_LATITUDE, MAX_LATITUDE), lon)
}

#[allow(clippy::cast_possible_truncation)]
#[must_use]
pub fn visible_tile_layouts(map: &MapModel) -> Vec<MapTileLayout> {
    let zoom = clamp_zoom(map.zoom);
    let width = map.viewport_width.max(1.0);
    let height = map.viewport_height.max(1.0);
    let (center_x, center_y) = lat_lon_to_world(map.center_lat, map.center_lon, zoom);
    let tiles_per_side = 1_i32.checked_shl(u32::from(zoom)).unwrap_or(i32::MAX);

    let min_x = ((center_x - width / 2.0) / TILE_SIZE).floor() as i32 - 1;
    let max_x = ((center_x + width / 2.0) / TILE_SIZE).floor() as i32 + 1;
    let min_y = ((center_y - height / 2.0) / TILE_SIZE).floor() as i32 - 1;
    let max_y = ((center_y + height / 2.0) / TILE_SIZE).floor() as i32 + 1;

    let mut layouts = Vec::new();

    for tile_y in min_y..=max_y {
        if tile_y < 0 || tile_y >= tiles_per_side {
            continue;
        }

        for tile_x in min_x..=max_x {
            let wrapped_x = tile_x.rem_euclid(tiles_per_side);
            let key = TileKey {
                source: map.source,
                zoom,
                x: wrapped_x.cast_unsigned(),
                y: tile_y.cast_unsigned(),
            };
            let x = f64::from(tile_x) * TILE_SIZE - center_x + width / 2.0;
            let y = f64::from(tile_y) * TILE_SIZE - center_y + height / 2.0;

            if x > width || y > height || x + TILE_SIZE < 0.0 || y + TILE_SIZE < 0.0 {
                continue;
            }

            layouts.push(MapTileLayout { key, x, y });
        }
    }

    layouts
}

#[must_use]
pub fn missing_tile_requests(map: &MapModel) -> Vec<TileRequest> {
    let mut seen = BTreeSet::new();
    let mut requests = Vec::new();

    for layout in visible_tile_layouts(map) {
        if seen.insert(layout.key) {
            let key = layout.key;
            requests.push(TileRequest {
                key,
                url: key.source.tile_url(key.zoom, key.x, key.y),
            });
        }
    }

    requests
}

#[must_use]
pub fn fit_view(
    points: impl IntoIterator<Item = GeoPoint>,
    width: f64,
    height: f64,
) -> Option<(f64, f64, u8)> {
    let mut any = false;
    let mut min_lat = f64::MAX;
    let mut max_lat = f64::MIN;
    let mut min_lon = f64::MAX;
    let mut max_lon = f64::MIN;
    let mut shifted_min_lon = f64::MAX;
    let mut shifted_max_lon = f64::MIN;

    for point in points {
        if !point.is_valid() {
            continue;
        }

        any = true;
        min_lat = min_lat.min(point.lat);
        max_lat = max_lat.max(point.lat);
        min_lon = min_lon.min(point.lon);
        max_lon = max_lon.max(point.lon);

        let shifted_lon = if point.lon < 0.0 {
            point.lon + 360.0
        } else {
            point.lon
        };
        shifted_min_lon = shifted_min_lon.min(shifted_lon);
        shifted_max_lon = shifted_max_lon.max(shifted_lon);
    }

    if !any {
        return None;
    }

    // A set that straddles the antimeridian has a 359° arithmetic span. Shift
    // western longitudes by +360° so the span is the short way around.
    let shifted = max_lon - min_lon > 180.0;
    if shifted {
        min_lon = shifted_min_lon;
        max_lon = shifted_max_lon;
    }

    // Fit vertically in projected (Mercator) space; the arithmetic latitude
    // midpoint is not the visual centre for wide latitude ranges.
    let center_lat = {
        let (_, min_y) = lat_lon_to_world(min_lat, 0.0, 0);
        let (_, max_y) = lat_lon_to_world(max_lat, 0.0, 0);
        world_to_lat_lon(0.0, f64::midpoint(min_y, max_y), 0).0
    };
    let center_lon = if shifted {
        (f64::midpoint(min_lon, max_lon) + 180.0).rem_euclid(360.0) - 180.0
    } else {
        f64::midpoint(min_lon, max_lon)
    };
    let target_width = width.max(1.0) * 0.72;
    let target_height = height.max(1.0) * 0.72;

    let mut zoom = MAX_ZOOM;
    while zoom > MIN_ZOOM {
        let (min_x, min_y) = lat_lon_to_world(min_lat, max_lon, zoom);
        let (max_x, max_y) = lat_lon_to_world(max_lat, min_lon, zoom);

        if (max_x - min_x).abs() <= target_width && (max_y - min_y).abs() <= target_height {
            break;
        }

        zoom -= 1;
    }

    Some((center_lat, center_lon, clamp_zoom(zoom)))
}

#[must_use]
pub fn build_map_view(map: &MapModel) -> MapView {
    let width = map.viewport_width.max(1.0);
    let height = map.viewport_height.max(1.0);
    let zoom = clamp_zoom(map.zoom);
    let tiles = visible_tile_layouts(map)
        .into_iter()
        .map(|layout| MapTileView {
            key: layout.key,
            x: layout.x,
            y: layout.y,
            data_url: None,
        })
        .collect::<Vec<_>>();
    let center = lat_lon_to_world(map.center_lat, map.center_lon, zoom);
    let project_point = |point| project_with_center(point, center, zoom, width, height);

    MapView {
        center_lat: map.center_lat,
        center_lon: map.center_lon,
        zoom,
        source: map.source,
        attribution: map.source.attribution(),
        follow: map.follow,
        show_vehicle: map.show_vehicle,
        show_gps1: map.show_gps1,
        show_gps2: map.show_gps2,
        show_mission: map.show_mission,
        show_mission_line: map.show_mission_line,
        width,
        height,
        tiles,
        vehicle_trail: project_trail(&map.vehicle_trail, project_point),
        gps1_trail: project_trail(&map.gps1_trail, project_point),
        gps2_trail: project_trail(&map.gps2_trail, project_point),
        mission: project_mission(&map.mission, project_point),
        home: map.home.map(project_point),
        current: map.current.map(project_point),
        heading_deg: map.heading_deg,
        has_position: map.has_position,
    }
}

fn project_trail(points: &[GeoPoint], project_point: impl Fn(GeoPoint) -> (f64, f64)) -> TrailView {
    let before_last = TRAIL_RENDER_POINTS.saturating_sub(1).max(1);
    let step = points.len().div_ceil(before_last).max(1);
    let mut projected = points
        .iter()
        .step_by(step)
        .filter(|point| point.is_valid())
        .map(|point| project_point(*point))
        .take(before_last)
        .collect::<Vec<_>>();

    if let Some(last) = points.last()
        && last.is_valid()
    {
        let projected_last = project_point(*last);
        if projected.last().copied() != Some(projected_last) {
            projected.push(projected_last);
        }
    }

    TrailView { points: projected }
}

fn project_mission(
    mission: &BTreeMap<u16, GeoPoint>,
    project_point: impl Fn(GeoPoint) -> (f64, f64),
) -> Vec<MissionItemView> {
    let step = mission.len().div_ceil(MISSION_RENDER_POINTS).max(1);

    mission
        .iter()
        .step_by(step)
        .filter(|(_, point)| point.is_valid())
        .map(|(seq, point)| {
            let (x, y) = project_point(*point);
            MissionItemView { seq: *seq, x, y }
        })
        .collect()
}

#[must_use]
pub fn all_view_points(map: &MapModel) -> Vec<GeoPoint> {
    let mut points = Vec::new();
    points.extend_from_slice(&map.vehicle_trail);
    points.extend_from_slice(&map.gps1_trail);
    points.extend_from_slice(&map.gps2_trail);
    points.extend(map.mission.values().copied());
    points.extend(map.home);
    points.extend(map.current);

    points
}
