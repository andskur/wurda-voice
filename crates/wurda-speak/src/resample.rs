//! Deterministic polyphase windowed-sinc resampler (24 kHz -> 16 kHz).
//!
//! Zero external dependencies and `#![forbid(unsafe_code)]`.

use std::f64::consts::PI;

/// Resample mono audio from 24 kHz to 16 kHz (exact ratio 2:3) using a
/// Blackman-windowed sinc low-pass filter (`cutoff = 0.91 * Nyquist_16k`).
///
/// Output length matches `floor(input.len() * 2 / 3)`.
pub fn resample_24k_to_16k(input: &[f32]) -> Vec<f32> {
    if input.is_empty() {
        return Vec::new();
    }
    let out_len = input.len() * 2 / 3;
    // Two polyphase kernels corresponding to fractional offsets 0.0 and 1.5 in input samples.
    // Half-width of 32 input samples => 65 taps, sharp transition well below 8 kHz Nyquist.
    const HALF: isize = 32;
    const TAPS: usize = (HALF as usize) * 2 + 1;
    // Normalized cutoff in cycles per input sample (24 kHz): 0.91 * 8000 / 24000.
    let fc = 0.91 * (8000.0 / 24000.0);

    let make_kernel = |frac: f64| -> [f32; TAPS] {
        let mut k = [0.0f64; TAPS];
        let mut sum = 0.0f64;
        for (idx, slot) in k.iter_mut().enumerate() {
            let n = idx as isize - HALF;
            let t = (n as f64) - frac;
            let sinc = if t.abs() < 1e-12 {
                2.0 * fc
            } else {
                (2.0 * PI * fc * t).sin() / (PI * t)
            };
            // Blackman window centered at frac over [-HALF, HALF].
            let u = (t + HALF as f64) / (2.0 * HALF as f64);
            let win = if (0.0..=1.0).contains(&u) {
                0.42 - 0.5 * (2.0 * PI * u).cos() + 0.08 * (4.0 * PI * u).cos()
            } else {
                0.0
            };
            let v = sinc * win;
            *slot = v;
            sum += v;
        }
        let mut out = [0.0f32; TAPS];
        if sum.abs() > 1e-12 {
            for (o, v) in out.iter_mut().zip(k.iter()) {
                *o = (*v / sum) as f32;
            }
        }
        out
    };

    let k0 = make_kernel(0.0);
    let k1 = make_kernel(0.5);
    let in_len = input.len() as isize;

    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        // Output index i maps to input position i * 1.5:
        // even i -> integer base = (i / 2) * 3, frac = 0.0
        // odd  i -> integer base = (i / 2) * 3 + 1, frac = 0.5
        let base = ((i / 2) * 3 + (i & 1)) as isize;
        let kernel = if (i & 1) == 0 { &k0 } else { &k1 };
        let mut acc = 0.0f32;
        for (tap_idx, &w) in kernel.iter().enumerate() {
            let src = base + (tap_idx as isize - HALF);
            if src >= 0 && src < in_len {
                acc += input[src as usize] * w;
            }
        }
        out.push(acc);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_low_frequency_sine_and_length() {
        let sr_in = 24000.0;
        let n_in = 2400usize;
        let freq = 440.0;
        let input: Vec<f32> = (0..n_in)
            .map(|i| (2.0 * PI * freq * (i as f64) / sr_in).sin() as f32)
            .collect();
        let out = resample_24k_to_16k(&input);
        assert_eq!(out.len(), 1600);
        // Mid-signal RMS should match ~0.707 closely.
        let mid = &out[200..1400];
        let rms = (mid.iter().map(|v| v * v).sum::<f32>() / mid.len() as f32).sqrt();
        assert!(
            (rms - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.02,
            "unexpected rms {rms}"
        );
    }

    #[test]
    fn attenuates_above_output_nyquist() {
        let sr_in = 24000.0;
        let n_in = 2400usize;
        let freq = 10000.0; // above 8 kHz Nyquist
        let input: Vec<f32> = (0..n_in)
            .map(|i| (2.0 * PI * freq * (i as f64) / sr_in).sin() as f32)
            .collect();
        let out = resample_24k_to_16k(&input);
        let mid = &out[200..1400];
        let peak = mid.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
        assert!(peak < 0.01, "alias not attenuated: peak={peak}");
    }
}
