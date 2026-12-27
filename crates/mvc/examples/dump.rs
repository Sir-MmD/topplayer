//! Writes the side by side pictures of an H.264 file to standard output. For tests.
use std::io::Write;
use topplayer_mvc::{Decoder, Splitter};

fn main() {
    let data = std::fs::read(std::env::args().nth(1).expect("a file")).expect("read");
    let (mut decoder, mut splitter, mut pictures) = (Decoder::new().expect("decoder"), Splitter::default(), Vec::new());
    let start = std::time::Instant::now();
    splitter.push(&data, |n| decoder.send(n, &mut pictures));
    splitter.finish(|n| decoder.send(n, &mut pictures));
    decoder.finish(&mut pictures);
    eprintln!("{} pictures of 2x{}x{}, {} with both views, in {:?}", pictures.len(), pictures[0].width, pictures[0].height, pictures.iter().filter(|p| p.two_views).count(), start.elapsed());
    eprintln!("sent order {:?}", pictures.iter().map(|p| p.sent).take(12).collect::<Vec<_>>());
    pictures.iter().for_each(|p| std::io::stdout().write_all(&p.data).expect("write"));
}
