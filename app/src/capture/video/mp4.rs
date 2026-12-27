//! Oberste MP4-Boxen auflisten (zeigt, ob moov vor mdat steht = faststart).

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub fn top_level_boxes(path: &Path) -> std::io::Result<Vec<(String, u64, u64)>> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let mut pos = 0u64;
    let mut out = Vec::new();
    while pos + 8 <= len {
        f.seek(SeekFrom::Start(pos))?;
        let mut h = [0u8; 8];
        f.read_exact(&mut h)?;
        let mut size = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
        let kind = String::from_utf8_lossy(&h[4..8]).to_string();
        if size == 1 {
            let mut l = [0u8; 8];
            f.read_exact(&mut l)?;
            size = u64::from_be_bytes(l);
        } else if size == 0 {
            size = len - pos;
        }
        out.push((kind, pos, size));
        if size < 8 {
            break;
        }
        pos += size;
    }
    Ok(out)
}

const CONTAINERS: [&[u8; 4]; 6] = [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"edts"];

fn be32(d: &[u8], i: usize) -> u32 {
    u32::from_be_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]])
}

/// Alle stco/co64-Eintraege in `moov` um `delta` verschieben. Gibt die Zahl der Eintraege zurueck.
fn shift_chunk_offsets(d: &mut [u8], start: usize, end: usize, delta: u64) -> std::io::Result<usize> {
    let mut pos = start;
    let mut n = 0;
    while pos + 8 <= end {
        let size = be32(d, pos) as usize;
        let kind: [u8; 4] = d[pos + 4..pos + 8].try_into().unwrap();
        if size < 8 || pos + size > end {
            return Err(std::io::Error::other(format!("kaputte Box {} bei {pos}", String::from_utf8_lossy(&kind))));
        }
        if CONTAINERS.iter().any(|c| **c == kind) {
            n += shift_chunk_offsets(d, pos + 8, pos + size, delta)?;
        } else if &kind == b"stco" {
            let count = be32(d, pos + 12) as usize;
            for k in 0..count {
                let i = pos + 16 + k * 4;
                let v = be32(d, i) as u64 + delta;
                let v32 = u32::try_from(v).map_err(|_| std::io::Error::other("stco-Ueberlauf, co64 noetig"))?;
                d[i..i + 4].copy_from_slice(&v32.to_be_bytes());
            }
            n += count;
        } else if &kind == b"co64" {
            let count = be32(d, pos + 12) as usize;
            for k in 0..count {
                let i = pos + 16 + k * 8;
                let v = u64::from_be_bytes(d[i..i + 8].try_into().unwrap()) + delta;
                d[i..i + 8].copy_from_slice(&v.to_be_bytes());
            }
            n += count;
        }
        pos += size;
    }
    Ok(n)
}

/// faststart wie qt-faststart: moov vor das erste mdat ziehen, Chunk-Offsets anpassen.
/// Liest die Datei ganz ein (Videos im Qualitaetsmodus meist unter 20 MB je Minute).
pub fn faststart(src: &Path, dst: &Path) -> std::io::Result<String> {
    let data = std::fs::read(src)?;
    let boxes = top_level_boxes(src)?;
    let moov = boxes.iter().find(|b| b.0 == "moov").ok_or(std::io::Error::other("kein moov"))?.clone();
    let mdat_idx = boxes.iter().position(|b| b.0 == "mdat").ok_or(std::io::Error::other("kein mdat"))?;
    let moov_idx = boxes.iter().position(|b| b.0 == "moov").unwrap();
    if moov_idx < mdat_idx {
        std::fs::write(dst, &data)?;
        return Ok("moov stand schon vorn".into());
    }
    let (mo, ms) = (moov.1 as usize, moov.2 as usize);
    let mut moov_bytes = data[mo..mo + ms].to_vec();
    let entries = shift_chunk_offsets(&mut moov_bytes, 8, ms, ms as u64)?;
    let mut out = Vec::with_capacity(data.len());
    for (i, (kind, off, size)) in boxes.iter().enumerate() {
        if i == mdat_idx {
            out.extend_from_slice(&moov_bytes);
        }
        if kind == "moov" {
            continue;
        }
        out.extend_from_slice(&data[*off as usize..(*off + *size) as usize]);
    }
    let tmp = dst.with_extension("faststart.tmp");
    std::fs::write(&tmp, &out)?;
    std::fs::rename(&tmp, dst)?;
    Ok(format!("moov ({ms} Byte) vor mdat gezogen, {entries} Chunk-Offsets angepasst"))
}

pub fn describe(path: &Path) -> String {
    match top_level_boxes(path) {
        Ok(b) => {
            let list: Vec<String> = b.iter().map(|(k, p, s)| format!("{k}@{p}({s})")).collect();
            let moov = b.iter().position(|x| x.0 == "moov");
            let mdat = b.iter().position(|x| x.0 == "mdat");
            let verdict = match (moov, mdat) {
                (Some(a), Some(d)) if a < d => "moov VOR mdat (faststart)",
                (Some(_), Some(_)) => "moov NACH mdat (kein faststart)",
                _ => "moov/mdat nicht gefunden",
            };
            format!("{} -> {}", list.join(" "), verdict)
        }
        Err(e) => format!("Fehler: {e}"),
    }
}
