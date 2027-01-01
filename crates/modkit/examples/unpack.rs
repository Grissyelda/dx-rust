//! What a download is, and what comes out of it: `unpack <file> <folder> [run]` (run: with the Wine / Proton found).

fn main() {
    let a: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    let kind = modkit::archive::sniff(&a[0]).unwrap();
    println!("{}: {kind:?}, {}", a[0].display(), kind.describe());
    if a.len() > 2 {
        let with = modkit::runner::find();
        println!("with {with:?}");
        let game = std::env::var_os("GAME").map(std::path::PathBuf::from).unwrap_or_default();
        println!("{:?}", modkit::runner::run(&with.unwrap(), &a[0], &game, &a[1].join("work"), &a[1].join("out"), &mut |p, t| println!("{p:.2} {t}")));
        return;
    }
    let t = std::time::Instant::now();
    println!("{:?} in {:.1} s", modkit::archive::unpack(&a[0], kind, &a[1], &mut |_, _| ()), t.elapsed().as_secs_f32());
}
