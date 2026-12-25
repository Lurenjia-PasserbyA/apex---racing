fn main() {
    for f in ["assets/cards/cards.ron", "assets/tracks/plateau.ron", "assets/tracks/industrial.ron", "assets/tracks/ridge.ron"] {
        let t = std::fs::read_to_string(f).unwrap();
        match ron::from_str::<ron::Value>(&t) {
            Ok(v) => println!("{f}: OK ({})", match v { ron::Value::Seq(s) => format!("{} entries", s.len()), _ => "single".into() }),
            Err(e) => println!("{f}: FAIL {e}"),
        }
    }
}
