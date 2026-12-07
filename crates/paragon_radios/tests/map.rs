//! Every district's pin, and the heroes' base, lands inside its own district's outline on the
//! map art, and not inside a smaller one nested in it (Terra Volta sits within Independence Port).

use paragon_radios::CityMap;
use std::collections::BTreeSet;
use std::path::PathBuf;

struct Outline {
    district: String,
    corners: Vec<(f64, f64)>,
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let end = start + tag[start..].find('"')?;
    Some(&tag[start..end])
}

fn number(tag: &str, name: &str) -> f64 {
    attribute(tag, name).map_or(0.0, |value| value.parse().expect("a number"))
}

fn outlines(svg: &str) -> Vec<Outline> {
    let mut found = Vec::new();
    for piece in svg.split('<').skip(1) {
        let tag = piece.split('>').next().unwrap_or_default();
        let Some(district) = attribute(tag, "data-district") else {
            continue;
        };
        let corners = if tag.starts_with("rect") {
            let (x, y) = (number(tag, "x"), number(tag, "y"));
            let (w, h) = (number(tag, "width"), number(tag, "height"));
            vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
        } else {
            let values: Vec<f64> = attribute(tag, "points")
                .expect("points")
                .split([' ', ','])
                .filter(|part| !part.is_empty())
                .map(|part| part.parse().expect("a number"))
                .collect();
            values.chunks(2).map(|pair| (pair[0], pair[1])).collect()
        };
        found.push(Outline {
            district: district.to_owned(),
            corners,
        });
    }
    found
}

/// An open outline (Siren's Call is drawn as one) counts as closed by its last side.
fn contains(corners: &[(f64, f64)], (x, y): (f64, f64)) -> bool {
    let mut inside = false;
    let mut previous = corners[corners.len() - 1];
    for &corner in corners {
        let ((x1, y1), (x2, y2)) = (corner, previous);
        if (y1 > y) != (y2 > y) && x < (x2 - x1) * (y - y1) / (y2 - y1) + x1 {
            inside = !inside;
        }
        previous = corner;
    }
    inside
}

fn area(corners: &[(f64, f64)]) -> f64 {
    let mut twice = 0.0;
    let mut previous = corners[corners.len() - 1];
    for &corner in corners {
        twice += previous.0 * corner.1 - corner.0 * previous.1;
        previous = corner;
    }
    (twice / 2.0).abs()
}

fn art() -> String {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/assets/img/paragon-radios-map.svg");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"))
}

#[test]
fn every_pin_lands_in_its_own_district() {
    let map = CityMap::bundled().expect("districts parse");
    let svg = art();
    let view_box = format!("viewBox=\"0 0 {} {}\"", map.width, map.height);
    assert!(svg.contains(&view_box), "the art is {view_box}");

    let outlines = outlines(&svg);
    let drawn: BTreeSet<&str> = outlines.iter().map(|o| o.district.as_str()).collect();
    let listed: BTreeSet<&str> = map.districts.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(
        drawn, listed,
        "the art and the list name the same districts"
    );
    assert_eq!(
        listed.len(),
        map.districts.len(),
        "no district listed twice"
    );

    let base = (map.base.district.as_str(), "the base", map.base.at);
    let pins = map
        .districts
        .iter()
        .map(|d| (d.id.as_str(), d.name.as_str(), d.pin));
    for (id, name, [x, y]) in pins.chain([base]) {
        let smallest = outlines
            .iter()
            .filter(|outline| contains(&outline.corners, (x, y)))
            .min_by(|a, b| area(&a.corners).total_cmp(&area(&b.corners)))
            .unwrap_or_else(|| panic!("{name}'s pin is in no district"));
        assert_eq!(smallest.district, id, "{name}'s pin");
    }
}
