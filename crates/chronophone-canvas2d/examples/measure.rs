//! Prints `measureText` widths: `cargo run --example measure -- '<font>' text…`.
fn main() {
    let mut args = std::env::args().skip(1);
    let font = args.next().expect("a CSS font");
    for text in args {
        println!("{:10.4}  {text:?}", chronophone_canvas2d::measure_text(&font, &text));
    }
}
