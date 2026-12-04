//! `Generator` against numpy itself: 10⁶ draws per seed, compared bit for bit.
//!
//! Needs `python3` with numpy (the TypeScript studio's audio environment); skipped otherwise.
//! `CHRONOPHONE_PYTHON` selects the interpreter.

use std::process::Command;

use chronophone_audio::rng::Generator;

const SEEDS: [u64; 6] = [0, 1, 7, 42, (1 << 32) + 5, (1 << 53) - 1];
/// Draws per seed: blocks of uniforms and normals interleaved, as the synthesiser does.
const BLOCKS: usize = 100;
const BLOCK: usize = 5_000;

fn python() -> String {
    std::env::var("CHRONOPHONE_PYTHON").unwrap_or_else(|_| "python3".into())
}

fn numpy_draws(seed: u64) -> Option<Vec<u64>> {
    let script = format!(
        "import sys, numpy as np\n\
         g = np.random.default_rng({seed})\n\
         out = []\n\
         for b in range({BLOCKS}):\n\
         \x20   out.append(g.random({BLOCK}))\n\
         \x20   out.append(g.standard_normal({BLOCK}))\n\
         sys.stdout.buffer.write(np.concatenate(out).astype('<f8').tobytes())\n"
    );
    let out = Command::new(python()).args(["-I", "-c", &script]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(out.stdout.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect())
}

#[test]
fn identical_to_numpy() {
    for seed in SEEDS {
        let Some(expected) = numpy_draws(seed) else {
            eprintln!("numpy rng parity skipped: python3 with numpy not found");
            return;
        };
        let mut g = Generator::new(seed);
        let mut got = Vec::with_capacity(expected.len());
        for _ in 0..BLOCKS {
            got.extend((0..BLOCK).map(|_| g.random().to_bits()));
            got.extend((0..BLOCK).map(|_| g.standard_normal().to_bits()));
        }
        assert_eq!(got.len(), expected.len());
        if let Some(i) = got.iter().zip(&expected).position(|(a, b)| a != b) {
            panic!(
                "seed {seed}: draw {i} differs: {} vs numpy {}",
                f64::from_bits(got[i]),
                f64::from_bits(expected[i])
            );
        }
    }
}
