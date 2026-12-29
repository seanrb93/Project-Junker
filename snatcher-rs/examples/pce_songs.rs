//! Plays the PC Engine version's songs into raw 178977 Hz stereo files: pce_songs <PC Engine disc> <dir> <seconds>
use snatcher::pce_music::{PceMusic, CLOCK, DIV};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let disc = snatcher::disc::Disc::open_tracks(std::path::Path::new(&a[1])).expect("disc");
    let new = PceMusic::load(&disc).expect("not the PC Engine version");
    let n = (CLOCK / DIV) as usize * a[3].parse::<usize>().unwrap();
    std::thread::scope(|s| {
        for part in 0..8u8 {
            let (new, a) = (new.clone(), &a);
            s.spawn(move || {
                for song in (0x80 + part..0xC0).step_by(8) {
                    let mut m = new.clone();
                    m.play(song);
                    let mut out = Vec::with_capacity(n);
                    let (mut l, mut r) = (0, 0);
                    // averaged down by four, plenty for a listen
                    for i in 1..=n {
                        let v = m.step();
                        (l, r) = (l + v.0, r + v.1);
                        if i % 4 == 0 {
                            for v in [l / 4, r / 4] { out.extend_from_slice(&(v.clamp(-32768, 32767) as i16).to_le_bytes()); }
                            (l, r) = (0, 0);
                        }
                    }
                    std::fs::write(format!("{}/{song:02x}.pcm", a[2]), out).unwrap();
                }
            });
        }
    });
}
