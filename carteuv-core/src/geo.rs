//! Web-Mercator map projection and map view construction.

use std::collections::BTreeSet;

use crate::model::{
    GeoPoint, MapModel, MapTileView, MapView, TILE_SIZE, TileKey, TileRequest, TrailView,
    MAP_VIEW_HEIGHT, MAP_VIEW_WIDTH,
};

const MAX_LATITUDE: f64 = 85.051_128_78;
const MIN_ZOOM: u8 = 1;
const MAX_ZOOM: u8 = 19;
const TRAIL_RENDER_POINTS: usize = 3000;

#[derive(Debug, Clone)]
pub struct MapTileLayout {
    pub key: TileKey,
    pub url: String,
    pub x: f64,
    pub y: f64,
}

#[must_use]
pub fn clamp_zoom(zoom: u8) -> u8 {
    zoom.clamp(MIN_ZOOM, MAX_ZOOM)
}

#[must_use]
pub fn world_size(zoom: u8) -> f64 {
    TILE_SIZE * f64::from(1_u32 << zoom)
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
    let n = std::f64::consts::PI - 2.0 * std::f64::consts::PI * y / world;
    let lat = n.sinh().atan().to_degrees();

    (lat, lon)
}

#[must_use]
pub fn project(point: GeoPoint, center_lat: f64, center_lon: f64, zoom: u8) -> (f64, f64) {
    let (center_x, center_y) = lat_lon_to_world(center_lat, center_lon, zoom);
    let (point_x, point_y) = lat_lon_to_world(point.lat, point.lon, zoom);

    (
        MAP_VIEW_WIDTH / 2.0 + point_x - center_x,
        MAP_VIEW_HEIGHT / 2.0 + point_y - center_y,
    )
}

#[must_use]
pub fn pan_center(
    center_lat: f64,
    center_lon: f64,
    zoom: u8,
    dx: f64,
    dy: f64,
) -> (f64, f64) {
    let (cx, cy) = lat_lon_to_world(center_lat, center_lon, zoom);
    let (lat, lon) = world_to_lat_lon(cx - dx, cy - dy, zoom);

    (lat.clamp(-MAX_LATITUDE, MAX_LATITUDE), lon)
}

#[must_use]
pub fn visible_tile_layouts(map: &MapModel) -> Vec<MapTileLayout> {
    let zoom = clamp_zoom(map.zoom);
    let (center_x, center_y) = lat_lon_to_world(map.center_lat, map.center_lon, zoom);
    let tiles_per_side = i32::from(1_u8 << zoom);

    let min_x = ((center_x - MAP_VIEW_WIDTH / 2.0) / TILE_SIZE).floor() as i32 - 1;
    let max_x = ((center_x + MAP_VIEW_WIDTH / 2.0) / TILE_SIZE).floor() as i32 + 1;
    let min_y = ((center_y - MAP_VIEW_HEIGHT / 2.0) / TILE_SIZE).floor() as i32 - 1;
    let max_y = ((center_y + MAP_VIEW_HEIGHT / 2.0) / TILE_SIZE).floor() as i32 + 1;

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
                x: wrapped_x as u32,
                y: tile_y as u32,
            };
            let x = tile_x as f64 * TILE_SIZE - center_x + MAP_VIEW_WIDTH / 2.0;
            let y = tile_y as f64 * TILE_SIZE - center_y + MAP_VIEW_HEIGHT / 2.0;

            if x > MAP_VIEW_WIDTH || y > MAP_VIEW_HEIGHT || x + TILE_SIZE < 0.0 || y + TILE_SIZE < 0.0
            {
                continue;
            }

            layouts.push(MapTileLayout {
                key,
                url: key.source.tile_url(key.zoom, key.x, key.y),
                x,
                y,
            });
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
            requests.push(TileRequest {
                key: layout.key,
                url: layout.url,
            });
        }
    }

    requests
}

#[must_use]
pub fn fit_view(points: impl IntoIterator<Item = GeoPoint>) -> Option<(f64, f64, u8)> {
    let mut min_lat = f64::MAX;
    let mut max_lat = f64::MIN;
    let mut min_lon = f64::MAX;
    let mut max_lon = f64::MIN;
    let mut any = false;

    for point in points {
        if !point.is_valid() {
            continue;
        }

        any = true;
        min_lat = min_lat.min(point.lat);
        max_lat = max_lat.max(point.lat);
        min_lon = min_lon.min(point.lon);
        max_lon = max_lon.max(point.lon);
    }

    if !any {
        return None;
    }

    let center_lat = (min_lat + max_lat) / 2.0;
    let center_lon = (min_lon + max_lon) / 2.0;
    let target_width = MAP_VIEW_WIDTH * 0.72;
    let target_height = MAP_VIEW_HEIGHT * 0.72;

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
    let tiles = visible_tile_layouts(map)
        .into_iter()
        .map(|layout| MapTileView {
            key: layout.key,
            x: layout.x,
            y: layout.y,
            data_url: None,
        })
        .collect::<Vec<_>>();

    MapView {
        center_lat: map.center_lat,
        center_lon: map.center_lon,
        zoom: clamp_zoom(map.zoom),
        source: map.source,
        attribution: map.source.attribution(),
        follow: map.follow,
        show_vehicle: map.show_vehicle,
        show_gps1: map.show_gps1,
        show_gps2: map.show_gps2,
        tiles,
        vehicle_trail: project_trail(&map.vehicle_trail, map),
        gps1_trail: project_trail(&map.gps1_trail, map),
        gps2_trail: project_trail(&map.gps2_trail, map),
        home: map
            .home
            .map(|point| project(point, map.center_lat, map.center_lon, map.zoom)),
        current: map
            .current
            .map(|point| project(point, map.center_lat, map.center_lon, map.zoom)),
        heading_deg: map.heading_deg,
        has_position: map.has_position,
    }
}

fn project_trail(points: &[GeoPoint], map: &MapModel) -> TrailView {
    let step = points.len().div_ceil(TRAIL_RENDER_POINTS).max(1);
    let mut projected = Vec::with_capacity(points.len().min(TRAIL_RENDER_POINTS) + 1);

    for point in points.iter().step_by(step) {
        if !point.is_valid() {
            continue;
        }

        let (x, y) = project(*point, map.center_lat, map.center_lon, map.zoom);
        projected.push((x, y));
    }

    if let Some(last) = points.last() {
        if projected.last().copied() != Some(project(
            *last,
            map.center_lat,
            map.center_lon,
            map.zoom,
        )) && last.is_valid()
        {
            projected.push(project(
                *last,
                map.center_lat,
                map.center_lon,
                map.zoom,
            ));
        }
    }

    TrailView { points: projected }
}

#[must_use]
pub fn all_view_points(map: &MapModel) -> Vec<GeoPoint> {
    let mut points = Vec::new();
    points.extend_from_slice(&map.vehicle_trail);
    points.extend_from_slice(&map.gps1_trail);
    points.extend_from_slice(&map.gps2_trail);
    points.extend(map.home);
    points.extend(map.current);

    points
}
