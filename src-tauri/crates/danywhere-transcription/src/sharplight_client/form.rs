//! The form a piece goes out in: a WAV of 16 kHz mono pcm16 in a
//! `multipart/form-data` body.

/// A boundary of its own for the form of a piece of `samples`.
pub(super) fn boundary_for(samples: usize) -> String {
    format!(
        "danywhere-piece-{:x}-{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|time| time.as_nanos())
            .unwrap_or_default(),
        samples
    )
}

/// `pcm` (16 kHz mono) as a WAV file of 16-bit samples.
pub(super) fn wav_of(pcm: &[f32]) -> Vec<u8> {
    let mut wav = wav_head(pcm.len());
    wav.extend_from_slice(&samples_of(pcm));
    wav
}

/// `pcm` as the 16-bit samples of a WAV file.
pub(super) fn samples_of(pcm: &[f32]) -> Vec<u8> {
    pcm.iter()
        .flat_map(|sample| {
            let scaled = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
            scaled.to_le_bytes()
        })
        .collect()
}

/// The head of a WAV file of `samples` 16-bit samples (16 kHz mono).
pub(super) fn wav_head(samples: usize) -> Vec<u8> {
    const RATE: u32 = 16_000;
    let data = (samples * 2) as u32;
    let mut wav = Vec::with_capacity(44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    wav
}

/// A `multipart/form-data` body with `fields` and the WAV `file`.
pub(super) fn multipart(boundary: &str, fields: &[(&str, String)], file: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(file.len() + 512);
    for (name, value) in fields {
        body.extend_from_slice(form_field(boundary, name, value).as_bytes());
    }
    body.extend_from_slice(&file_head(boundary));
    body.extend_from_slice(file);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(end_of_form(boundary).as_bytes());
    body
}

/// A text field of a form.
pub(super) fn form_field(boundary: &str, name: &str, value: &str) -> String {
    format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
}

/// What stands before the WAV's bytes in a form; a line's end follows them.
pub(super) fn file_head(boundary: &str) -> Vec<u8> {
    format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"piece.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
    )
    .into_bytes()
}

/// A form's last line.
pub(super) fn end_of_form(boundary: &str) -> String {
    format!("--{boundary}--\r\n")
}
