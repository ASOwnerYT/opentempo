//! Parametric Equalizer DSP & frequency response calculation.
//!
//! Mirrors the filter topologies in `app/utils/customEQFilter.py` and
//! `app/bean/audio_equalizer_option.py` (PeakNotch, BassShelf, TrebleShelf,
//! LowPass, HighPass) evaluated across 20 Hz - 20 kHz at Fs = 48 kHz.

use std::f64::consts::PI;

use crate::protocol::EqBandWire;

pub const SAMPLE_RATE: f64 = 48_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterType {
    Peak = 5,
    BassShelf = 3,
    TrebleShelf = 4,
    HighPass = 1,
    LowPass = 2,
}

impl FilterType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Peak => "Peak",
            Self::BassShelf => "Bass Shelf",
            Self::TrebleShelf => "Treble Shelf",
            Self::HighPass => "High-Pass",
            Self::LowPass => "Low-Pass",
        }
    }

    pub const ALL: [FilterType; 5] = [
        FilterType::Peak,
        FilterType::BassShelf,
        FilterType::TrebleShelf,
        FilterType::HighPass,
        FilterType::LowPass,
    ];
}

#[derive(Debug, Clone)]
pub struct EqBand {
    pub index: u8,
    pub enabled: bool,
    pub filter_type: FilterType,
    pub freq_hz: f32,
    pub min_freq: f32,
    pub max_freq: f32,
    pub gain_db: f32,
    pub q: f32,
}

impl EqBand {
    pub fn to_wire(&self) -> EqBandWire {
        EqBandWire {
            index: self.index,
            filter_type: self.filter_type as u8,
            freq_hz: self.freq_hz.round() as u16,
            gain_db: if self.enabled { self.gain_db } else { 0.0 },
            q: self.q,
        }
    }
}

/// Default 4-band headset parametric EQ (from `product_support_ec_config.py`).
pub fn default_headset_bands() -> Vec<EqBand> {
    vec![
        EqBand {
            index: 0,
            enabled: true,
            filter_type: FilterType::BassShelf,
            freq_hz: 100.0,
            min_freq: 20.0,
            max_freq: 200.0,
            gain_db: 1.5,
            q: 0.7,
        },
        EqBand {
            index: 1,
            enabled: true,
            filter_type: FilterType::Peak,
            freq_hz: 2000.0,
            min_freq: 201.0,
            max_freq: 3000.0,
            gain_db: 0.5,
            q: 1.0,
        },
        EqBand {
            index: 2,
            enabled: true,
            filter_type: FilterType::Peak,
            freq_hz: 4000.0,
            min_freq: 3001.0,
            max_freq: 5000.0,
            gain_db: -0.5,
            q: 1.1,
        },
        EqBand {
            index: 3,
            enabled: true,
            filter_type: FilterType::TrebleShelf,
            freq_hz: 8000.0,
            min_freq: 5001.0,
            max_freq: 10000.0,
            gain_db: 2.0,
            q: 0.7,
        },
    ]
}

/// Default 6-band speaker/soundbar EQ (`(62, 125, 250, 1000, 4000, 8000)` Hz).
pub fn default_speaker_bands() -> Vec<EqBand> {
    let specs: [(f32, f32, f32, FilterType); 6] = [
        (62.0, 20.0, 120.0, FilterType::BassShelf),
        (125.0, 80.0, 250.0, FilterType::Peak),
        (250.0, 150.0, 500.0, FilterType::Peak),
        (1000.0, 500.0, 2500.0, FilterType::Peak),
        (4000.0, 2000.0, 6000.0, FilterType::Peak),
        (8000.0, 5000.0, 16000.0, FilterType::TrebleShelf),
    ];
    specs
        .into_iter()
        .enumerate()
        .map(|(i, (f, min_f, max_f, ft))| EqBand {
            index: i as u8,
            enabled: true,
            filter_type: ft,
            freq_hz: f,
            min_freq: min_f,
            max_freq: max_f,
            gain_db: 0.0,
            q: 1.0,
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct EqPreset {
    pub id: u8,
    pub name: &'static str,
    pub subtitle: &'static str,
    pub gains_4: [f32; 4],
    pub gains_6: [f32; 6],
}

#[allow(dead_code)]
pub const EQ_PRESETS: &[EqPreset] = &[
    EqPreset {
        id: 0x00,
        name: "Classic",
        subtitle: "Balanced reference tuning",
        gains_4: [0.0, 0.0, 0.0, 0.0],
        gains_6: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    EqPreset {
        id: 0x01,
        name: "Bass Boost",
        subtitle: "Punchy low-end extension",
        gains_4: [4.5, 0.5, -0.5, 1.0],
        gains_6: [5.0, 3.5, 1.0, 0.0, 0.5, 1.0],
    },
    EqPreset {
        id: 0x02,
        name: "Clear Vocal",
        subtitle: "Forward midrange clarity",
        gains_4: [-1.0, 3.0, 2.5, 1.0],
        gains_6: [-1.5, -0.5, 1.0, 3.5, 2.5, 0.5],
    },
    EqPreset {
        id: 0x03,
        name: "Dynamic",
        subtitle: "V-shaped energy & sparkle",
        gains_4: [3.5, -1.0, 1.5, 3.5],
        gains_6: [4.0, 2.0, -1.0, -0.5, 2.0, 4.0],
    },
    EqPreset {
        id: 0x04,
        name: "Gaming",
        subtitle: "Footstep & transient focus",
        gains_4: [2.0, 1.5, 3.5, 2.5],
        gains_6: [2.5, 1.0, -1.0, 1.5, 3.5, 3.0],
    },
    EqPreset {
        id: 0x05,
        name: "Custom",
        subtitle: "User parametric profile",
        gains_4: [1.5, 0.5, -0.5, 2.0],
        gains_6: [2.0, 1.0, 0.0, 0.5, 1.5, 2.0],
    },
];

/// Exact digital biquad coefficients matching `app/utils/customEQFilter.py`
/// (`PeakNotch`, `BassFilter`, `TrebleFilter`, `LowPass`, `HighPass`, and `find_normalized_freq`).
#[derive(Debug, Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

fn find_normalized_freq(db_gain: f64, q: f64, target_db: f64, bass: bool) -> f64 {
    let a = 10.0_f64.powf(db_gain / 40.0);
    let target_lin = 10.0_f64.powf(target_db / 20.0);
    let c = a.sqrt() / q;

    let eval = |x: f64| -> f64 {
        let num = (1.0 - a * x * x).powi(2) + (c * x).powi(2);
        let den = (a - x * x).powi(2) + (c * x).powi(2);
        let h_sq = if bass {
            a * a * den / num
        } else {
            a * a * num / den
        };
        h_sq - target_lin * target_lin
    };

    let slope = if db_gain >= 0.0 { 12.0 } else { -12.0 };
    let r = 2.0_f64.powf(db_gain / (2.0 * slope));
    let (mut lo, mut hi) = if bass { (1.0 / r, 1.0) } else { (1.0, r) };
    let mut f_lo = eval(lo);
    if f_lo * eval(hi) > 0.0 {
        return 1.0;
    }
    for _ in 0..1000 {
        let mid = 0.5 * (lo + hi);
        let f_mid = eval(mid);
        if f_mid.abs() < 1e-6 || (hi - lo) * 0.5 < 1e-6 {
            return mid;
        }
        if f_lo * f_mid < 0.0 {
            hi = mid;
        } else {
            lo = mid;
            f_lo = f_mid;
        }
    }
    0.5 * (lo + hi)
}

impl Biquad {
    fn design(band: &EqBand, fs: f64) -> Self {
        if !band.enabled {
            return Self {
                b0: 1.0,
                b1: 0.0,
                b2: 0.0,
                a1: 0.0,
                a2: 0.0,
            };
        }
        let freq = (band.freq_hz as f64).clamp(20.0, fs * 0.45);
        let q_user = (band.q as f64).clamp(0.3, 10.0);
        let gain = band.gain_db as f64;
        let t = 1.0 / fs;
        let omega_c = 2.0 * PI * freq;
        let omega_prewarped = (2.0 / t) * (omega_c * t * 0.5).tan();

        let (b0, b1, b2, a0, a1, a2) = match band.filter_type {
            FilterType::Peak => {
                if gain.abs() >= 6.0 {
                    // customEQFilter.py PeakNotch.design L67-79
                    let f_val = 10.0_f64.powf((if gain >= 0.0 { gain - 3.0 } else { gain + 3.0 }) / 20.0);
                    let k = 10.0_f64.powf(gain / 20.0);
                    let denom_inner = (k * k - f_val * f_val).abs().max(1e-12);
                    let inter_v1 = ((f_val * f_val - 1.0).abs() / denom_inner).sqrt();
                    let eta = k.sqrt() * inter_v1 * (PI * freq / fs / q_user).tan();
                    let omega_0 = 2.0 * PI * freq / fs;
                    let sk = k.sqrt();
                    let d = 1.0 + eta / sk;
                    let nb0 = (1.0 + eta * sk) / d;
                    let nb1 = (-2.0 * omega_0.cos()) / d;
                    let nb2 = (1.0 - eta * sk) / d;
                    let na2 = (1.0 - eta / sk) / d;
                    (nb0, nb1, nb2, 1.0, nb1, na2)
                } else {
                    // customEQFilter.py PeakNotch.design L81-94
                    let k = 10.0_f64.powf(gain / 40.0);
                    let v1 = omega_prewarped * t * 0.5;
                    let v1_sq = v1 * v1;
                    (
                        1.0 + v1 * k / q_user + v1_sq,
                        2.0 * (v1_sq - 1.0),
                        1.0 - v1 * k / q_user + v1_sq,
                        1.0 + v1 / (k * q_user) + v1_sq,
                        2.0 * (v1_sq - 1.0),
                        1.0 - v1 / (k * q_user) + v1_sq,
                    )
                }
            }
            FilterType::BassShelf => {
                // customEQFilter.py BassFilter.design L133-154
                let q = 1.0 / 2.0_f64.sqrt();
                let mut wp = omega_prewarped;
                if gain.abs() > 6.0 {
                    let target_db = if gain >= 0.0 { gain - 3.0 } else { gain + 3.0 };
                    let s0 = find_normalized_freq(gain, q, target_db, true);
                    wp /= s0;
                }
                let k = 10.0_f64.powf(gain / 40.0);
                let v1 = wp * t * 0.5;
                let v1_sq = v1 * v1;
                let sk_q = k.sqrt() / q;
                (
                    k * (1.0 + sk_q * v1 + k * v1_sq),
                    2.0 * k * (k * v1_sq - 1.0),
                    k * (1.0 - sk_q * v1 + k * v1_sq),
                    k + sk_q * v1 + v1_sq,
                    2.0 * (v1_sq - k),
                    k - sk_q * v1 + v1_sq,
                )
            }
            FilterType::TrebleShelf => {
                // customEQFilter.py TrebleFilter.design L104-126
                let q = 1.0 / 2.0_f64.sqrt();
                let mut wp = omega_prewarped;
                if gain.abs() > 6.0 {
                    let target_db = if gain >= 0.0 { gain - 3.0 } else { gain + 3.0 };
                    let s0 = find_normalized_freq(gain, q, target_db, false);
                    wp /= s0;
                }
                let k = 10.0_f64.powf(gain / 40.0);
                let v1 = wp * t * 0.5;
                let v1_sq = v1 * v1;
                let sk_q = k.sqrt() / q;
                (
                    k * (k + sk_q * v1 + v1_sq),
                    2.0 * k * (v1_sq - k),
                    k * (k - sk_q * v1 + v1_sq),
                    1.0 + sk_q * v1 + k * v1_sq,
                    2.0 * (k * v1_sq - 1.0),
                    1.0 - sk_q * v1 + k * v1_sq,
                )
            }
            FilterType::LowPass => {
                // customEQFilter.py LowPass.design L163-181
                let q = 2.0_f64.sqrt();
                let v1 = omega_prewarped * t * 0.5;
                let v1_sq = v1 * v1;
                (
                    v1_sq,
                    2.0 * v1_sq,
                    v1_sq,
                    1.0 + 2.0 * v1 / q + v1_sq,
                    2.0 * (v1_sq - 1.0),
                    1.0 - 2.0 * v1 / q + v1_sq,
                )
            }
            FilterType::HighPass => {
                // customEQFilter.py HighPass.design L190-208
                let q = 2.0_f64.sqrt();
                let v1 = omega_prewarped * t * 0.5;
                let v1_sq = v1 * v1;
                (
                    1.0,
                    -2.0,
                    1.0,
                    1.0 + 2.0 * v1 / q + v1_sq,
                    2.0 * (v1_sq - 1.0),
                    1.0 - 2.0 * v1 / q + v1_sq,
                )
            }
        };

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }

    /// Magnitude response in dB at frequency `freq_hz`.
    fn magnitude_db(&self, freq_hz: f64, fs: f64) -> f64 {
        let w = 2.0 * PI * freq_hz / fs;
        let cos_w = w.cos();
        let sin_w = w.sin();
        let cos_2w = (2.0 * w).cos();
        let sin_2w = (2.0 * w).sin();

        let num_re = self.b0 + self.b1 * cos_w + self.b2 * cos_2w;
        let num_im = -(self.b1 * sin_w + self.b2 * sin_2w);
        let den_re = 1.0 + self.a1 * cos_w + self.a2 * cos_2w;
        let den_im = -(self.a1 * sin_w + self.a2 * sin_2w);

        let num_sq = num_re * num_re + num_im * num_im;
        let den_sq = (den_re * den_re + den_im * den_im).max(1e-18);
        10.0 * (num_sq / den_sq).max(1e-12).log10()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peak_notch_matches_target_gain_both_branches() {
        for target_gain in [-6.0_f32, -3.0, 0.0, 3.0, 6.0] {
            let band = EqBand {
                index: 0,
                enabled: true,
                filter_type: FilterType::Peak,
                freq_hz: 1000.0,
                min_freq: 20.0,
                max_freq: 20000.0,
                gain_db: target_gain,
                q: 1.0,
            };
            let bq = Biquad::design(&band, SAMPLE_RATE);
            let mag = bq.magnitude_db(1000.0, SAMPLE_RATE);
            assert!(
                (mag - target_gain as f64).abs() < 0.15,
                "gain={target_gain}, got={mag}"
            );
        }
    }

    #[test]
    fn shelf_filters_hit_expected_dc_and_hf_gain() {
        let bass = EqBand {
            index: 0,
            enabled: true,
            filter_type: FilterType::BassShelf,
            freq_hz: 120.0,
            min_freq: 20.0,
            max_freq: 300.0,
            gain_db: 4.0,
            q: 0.7,
        };
        let bq_b = Biquad::design(&bass, SAMPLE_RATE);
        assert!((bq_b.magnitude_db(20.0, SAMPLE_RATE) - 4.0).abs() < 0.3);
        assert!(bq_b.magnitude_db(10000.0, SAMPLE_RATE).abs() < 0.1);

        let treble = EqBand {
            index: 3,
            enabled: true,
            filter_type: FilterType::TrebleShelf,
            freq_hz: 6000.0,
            min_freq: 2000.0,
            max_freq: 12000.0,
            gain_db: -3.5,
            q: 0.7,
        };
        let bq_t = Biquad::design(&treble, SAMPLE_RATE);
        assert!(bq_t.magnitude_db(50.0, SAMPLE_RATE).abs() < 0.1);
        assert!((bq_t.magnitude_db(18000.0, SAMPLE_RATE) - (-3.5)).abs() < 0.5);
    }
}

/// Evaluate total magnitude response (dB) across `steps` log-spaced frequencies from 20 Hz to 20 kHz.
pub fn compute_frequency_curve(bands: &[EqBand], bass_boost_db: f32, steps: usize) -> Vec<(f64, f64)> {
    let mut biquads: Vec<Biquad> = bands
        .iter()
        .map(|b| Biquad::design(b, SAMPLE_RATE))
        .collect();
    if bass_boost_db.abs() > 0.01 {
        let bass_band = EqBand {
            index: 99,
            enabled: true,
            filter_type: FilterType::BassShelf,
            freq_hz: 85.0,
            min_freq: 20.0,
            max_freq: 200.0,
            gain_db: bass_boost_db,
            q: 0.7,
        };
        biquads.push(Biquad::design(&bass_band, SAMPLE_RATE));
    }

    let log_min = 20.0_f64.log10();
    let log_max = 20_000.0_f64.log10();
    let mut pts = Vec::with_capacity(steps);
    for i in 0..steps {
        let t = i as f64 / (steps.saturating_sub(1).max(1)) as f64;
        let freq = 10.0_f64.powf(log_min + t * (log_max - log_min));
        let mut db = 0.0;
        for bq in &biquads {
            db += bq.magnitude_db(freq, SAMPLE_RATE);
        }
        pts.push((freq, db.clamp(-12.0, 12.0)));
    }
    pts
}
