//! navchain <map.dx> [Class]: follow the level's navigation-point chain (LevelInfo.NavigationPointList, then each
//! point's nextNavigationPoint) and print the points in that order (only those of Class, if given).
use unreal_pkg::props::{self, Value};
fn props_of(pkg: &unreal_pkg::Package, i: usize) -> Vec<props::Property> {
    let e = &pkg.exports[i];
    let mut r = unreal_pkg::Reader::new(pkg.export_data(e), 0);
    if e.flags & props::RF_HAS_STACK != 0 && props::skip_state_frame(&mut r).is_err() {
        return Vec::new();
    }
    props::read_properties(pkg, &mut r).unwrap_or_default()
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let pkg = unreal_pkg::Package::open(std::path::Path::new(&a[1])).unwrap();
    let want = a.get(2).cloned();
    let li = pkg.exports.iter().position(|e| pkg.class_name(e.class_index) == "LevelInfo").expect("no LevelInfo");
    let mut cur = match props::find(&props_of(&pkg, li), "NavigationPointList") { Some(Value::Object(o)) => *o, _ => 0 };
    let mut n = 0;
    while cur > 0 && n < 100_000 {
        let i = cur as usize - 1;
        let class = pkg.class_name(pkg.exports[i].class_index);
        let ps = props_of(&pkg, i);
        if want.as_deref().map_or(true, |w| w == class) {
            let loc = match props::find(&ps, "Location") { Some(Value::Vector(v)) => format!("{:.0} {:.0} {:.0}", v[0], v[1], v[2]), _ => "-".into() };
            println!("{n:5} {class} {} ({loc})", pkg.object_path(cur));
        }
        cur = match props::find(&ps, "nextNavigationPoint") { Some(Value::Object(o)) => *o, _ => 0 };
        n += 1;
    }
    println!("{n} points in the chain");
}
