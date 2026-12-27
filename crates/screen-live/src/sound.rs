//! Signal sonore « table chaude » : deux notes montantes, fabriquées au premier usage.

use std::sync::OnceLock;

use crate::platform;

/// Échantillons par seconde.
const RATE: u32 = 44_100;
/// Notes : début en secondes, fréquence en hertz.
const NOTES: [(f32, f32); 2] = [(0.0, 659.3), (0.16, 987.8)];
/// Durée totale, en secondes.
const LENGTH: f32 = 0.9;

/// Joue le signal, sans attendre la fin.
pub(crate) fn play_hot() {
    static WAV: OnceLock<Vec<u8>> = OnceLock::new();
    let play = || {
        if let Err(e) = platform::play_wav(WAV.get_or_init(chime)) {
            log::warn!("signal sonore impossible : {e}");
        }
    };
    if let Err(e) = std::thread::Builder::new().name("son".into()).spawn(play) {
        log::warn!("signal sonore impossible : {e}");
    }
}

/// Le signal, en fichier WAV (mono, 16 bits).
fn chime() -> Vec<u8> {
    let samples = (LENGTH * RATE as f32) as u32;
    let size = samples * 2;
    let mut wav = Vec::with_capacity(44 + size as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16_u32.to_le_bytes());
    wav.extend(1_u16.to_le_bytes()); // PCM
    wav.extend(1_u16.to_le_bytes()); // mono
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(2_u16.to_le_bytes());
    wav.extend(16_u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(size.to_le_bytes());
    for i in 0..samples {
        let t = i as f32 / RATE as f32;
        let level: f32 = NOTES
            .iter()
            .filter(|(start, _)| t >= *start)
            .map(|(start, pitch)| {
                let t = t - start;
                // Attaque douce, puis extinction, comme une cloche.
                let envelope = (t / 0.008).min(1.0) * (-5.0 * t).exp();
                0.35 * envelope * (std::f32::consts::TAU * pitch * t).sin()
            })
            .sum();
        // Fondu final : pas de claquement à la coupure.
        let level = level * ((LENGTH - t) / 0.05).min(1.0);
        wav.extend(((level * f32::from(i16::MAX)) as i16).to_le_bytes());
    }
    wav
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chime_is_a_sound_wav_file() {
        let wav = chime();
        let word = |at: usize| u32::from_le_bytes([wav[at], wav[at + 1], wav[at + 2], wav[at + 3]]) as usize;
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(word(4), wav.len() - 8);
        assert_eq!(word(40), wav.len() - 44);
        let levels: Vec<i32> = wav[44..]
            .as_chunks()
            .0
            .iter()
            .map(|b| i32::from(i16::from_le_bytes(*b)).abs())
            .collect();
        let loudest = levels.iter().max().copied().unwrap_or(0);
        assert!((8_000..30_000).contains(&loudest), "{loudest}");
        assert!(levels[0] < 100 && levels[levels.len() - 1] < 100);
    }
}
