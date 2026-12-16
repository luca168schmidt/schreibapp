//! Kompakte, verlustfreie Kodierung von Strichpunkten (ab Format 4).
//!
//! Spaltenweise (alle x, dann alle y, …), jeweils als Differenz zum
//! Vorgänger, ZigZag-kodiert und als Varint geschrieben. Gleitkommazahlen
//! werden dafür bitgenau auf eine monotone Ganzzahl abgebildet: Nach dem
//! Laden sind alle Werte **bitidentisch** (Toleranz 0), auch −0.0 und NaN.
//! Die Platzersparnis kommt aus den kleinen Differenzen benachbarter Punkte
//! und der anschließenden Kompression des Archiveintrags.

use ink_core::stroke::StrokePoint;

/// Fehler beim Dekodieren (beschädigte Daten).
#[derive(Debug, thiserror::Error)]
#[error("Strichdaten beschädigt")]
pub struct Corrupt;

/// `f32`-Bits → monotone Ganzzahl (benachbarte Werte → kleine Differenz).
fn ordered(v: f32) -> u32 {
    let b = v.to_bits();
    if b & 0x8000_0000 == 0 {
        b | 0x8000_0000
    } else {
        !b
    }
}

fn unordered(o: u32) -> f32 {
    f32::from_bits(if o & 0x8000_0000 == 0 {
        !o
    } else {
        o & 0x7FFF_FFFF
    })
}

fn zigzag(d: i64) -> u64 {
    ((d << 1) ^ (d >> 63)).cast_unsigned()
}

fn unzigzag(z: u64) -> i64 {
    (z >> 1).cast_signed() ^ -((z & 1).cast_signed())
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn get_varint(data: &[u8], pos: &mut usize) -> Result<u64, Corrupt> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let b = *data.get(*pos).ok_or(Corrupt)?;
        *pos += 1;
        v |= u64::from(b & 0x7F) << shift;
        if b & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err(Corrupt)
}

fn put_column(out: &mut Vec<u8>, values: impl Iterator<Item = i64>) {
    let mut prev = 0i64;
    for v in values {
        put_varint(out, zigzag(v.wrapping_sub(prev)));
        prev = v;
    }
}

fn get_column(data: &[u8], pos: &mut usize, n: usize) -> Result<Vec<i64>, Corrupt> {
    let mut prev = 0i64;
    (0..n)
        .map(|_| {
            prev = prev.wrapping_add(unzigzag(get_varint(data, pos)?));
            Ok(prev)
        })
        .collect()
}

/// Punkte → Bytes.
#[must_use]
pub fn encode(points: &[StrokePoint]) -> Vec<u8> {
    let mut out = Vec::with_capacity(points.len() * 8 + 4);
    put_varint(&mut out, points.len() as u64);
    put_column(&mut out, points.iter().map(|p| i64::from(ordered(p.x))));
    put_column(&mut out, points.iter().map(|p| i64::from(ordered(p.y))));
    put_column(
        &mut out,
        points.iter().map(|p| i64::from(ordered(p.pressure))),
    );
    put_column(&mut out, points.iter().map(|p| i64::from(p.tilt_x)));
    put_column(&mut out, points.iter().map(|p| i64::from(p.tilt_y)));
    put_column(&mut out, points.iter().map(|p| i64::from(p.t_ms)));
    out
}

/// Bytes → Punkte.
///
/// # Errors
/// [`Corrupt`], wenn die Daten nicht vollständig oder ungültig sind.
pub fn decode(data: &[u8]) -> Result<Vec<StrokePoint>, Corrupt> {
    let mut pos = 0;
    let n = usize::try_from(get_varint(data, &mut pos)?).map_err(|_| Corrupt)?;
    // Jeder Punkt braucht mindestens 6 Bytes: schützt vor riesigen Allokationen.
    if n > data.len() / 6 + 1 {
        return Err(Corrupt);
    }
    let f = |v: i64| u32::try_from(v).map(unordered).map_err(|_| Corrupt);
    let i8_ = |v: i64| i8::try_from(v).map_err(|_| Corrupt);
    let xs = get_column(data, &mut pos, n)?;
    let ys = get_column(data, &mut pos, n)?;
    let ps = get_column(data, &mut pos, n)?;
    let txs = get_column(data, &mut pos, n)?;
    let tys = get_column(data, &mut pos, n)?;
    let ts = get_column(data, &mut pos, n)?;
    if pos != data.len() {
        return Err(Corrupt);
    }
    (0..n)
        .map(|i| {
            Ok(StrokePoint {
                x: f(xs[i])?,
                y: f(ys[i])?,
                pressure: f(ps[i])?,
                tilt_x: i8_(txs[i])?,
                tilt_y: i8_(tys[i])?,
                t_ms: u32::try_from(ts[i]).map_err(|_| Corrupt)?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same_bits(a: &[StrokePoint], b: &[StrokePoint]) -> bool {
        a.len() == b.len()
            && a.iter().zip(b).all(|(p, q)| {
                p.x.to_bits() == q.x.to_bits()
                    && p.y.to_bits() == q.y.to_bits()
                    && p.pressure.to_bits() == q.pressure.to_bits()
                    && (p.tilt_x, p.tilt_y, p.t_ms) == (q.tilt_x, q.tilt_y, q.t_ms)
            })
    }

    #[test]
    fn roundtrip_is_bit_exact_including_extremes() {
        let mut pts = crate::sample::stroke_at(120.5, 300.25, 500, 7).points;
        let mut odd = StrokePoint::new(-0.0, f32::MAX, f32::MIN_POSITIVE);
        odd.tilt_x = i8::MIN;
        odd.tilt_y = i8::MAX;
        odd.t_ms = u32::MAX;
        pts.push(odd);
        pts.push(StrokePoint::new(f32::NAN, -1.0e-40, 1.0));
        pts.push(StrokePoint::new(0.0, 0.0, 0.0)); // Zeit springt zurück
        let back = decode(&encode(&pts)).unwrap();
        assert!(same_bits(&pts, &back));
        assert!(decode(&encode(&[])).unwrap().is_empty());
    }

    #[test]
    fn realistic_points_need_few_bytes() {
        let pts = crate::sample::stroke_at(100.0, 100.0, 400, 3).points;
        let bytes = encode(&pts);
        // Unkodiert: 4+4+4+1+1+4 = 18 Bytes je Punkt (MessagePack mit Namen: ~45).
        assert!(bytes.len() < pts.len() * 13, "{} Bytes", bytes.len());
    }

    #[test]
    fn damaged_data_is_rejected() {
        let pts = crate::sample::stroke_at(1.0, 2.0, 30, 1).points;
        let bytes = encode(&pts);
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(decode(&longer).is_err());
        assert!(decode(&[0xFF; 3]).is_err());
    }
}
