//! `core::fmt::Display` для типов с фиксированной точкой без кучи (`no_std`, стековый буфер).
//!
//! Включается автоматически на хосте в debug-сборке либо явно фичей `display`.
//! В релизных и встраиваемых сборках по умолчанию выключен.

use core::fmt;

/// Записывает десятичное представление знакового/беззнакового значения `(raw, frac)`
/// с точностью до 6 знаков после точки (обрезая хвостовые нули).
pub fn fmt_fixed_i128(f: &mut fmt::Formatter<'_>, raw: i128, frac: u32) -> fmt::Result {
    if raw < 0 {
        f.write_str("-")?;
    }
    let abs = raw.unsigned_abs();
    let int_part = if frac >= 128 { 0 } else { abs >> frac };
    let frac_mask = if frac >= 128 {
        u128::MAX
    } else if frac == 0 {
        0
    } else {
        (1_u128 << frac) - 1
    };
    let mut frac_bits = abs & frac_mask;

    // Целая часть в стековый буфер
    let mut ibuf = [b'0'; 40];
    let mut ipos = ibuf.len();
    let mut v = int_part;
    if v == 0 {
        ipos -= 1;
    } else {
        while v > 0 {
            ipos -= 1;
            ibuf[ipos] = b'0' + ((v % 10) as u8);
            v /= 10;
        }
    }
    let int_str = core::str::from_utf8(&ibuf[ipos..]).unwrap_or("0");
    f.write_str(int_str)?;

    if frac == 0 || frac_bits == 0 {
        return Ok(());
    }

    // Дробная часть (до 6 знаков) без f64
    const DIGITS: usize = 6;
    let mut dbuf = [b'0'; DIGITS];
    let mut last_nonzero = 0usize;
    let mut has_nonzero = false;
    for (i, slot) in dbuf.iter_mut().enumerate() {
        frac_bits = frac_bits.wrapping_mul(10);
        let d = if frac >= 128 { 0 } else { (frac_bits >> frac) as u8 };
        frac_bits &= frac_mask;
        *slot = b'0' + d.min(9);
        if d != 0 {
            last_nonzero = i + 1;
            has_nonzero = true;
        }
    }
    if has_nonzero {
        f.write_str(".")?;
        let frac_str = core::str::from_utf8(&dbuf[..last_nonzero]).unwrap_or("");
        f.write_str(frac_str)?;
    }
    Ok(())
}

macro_rules! impl_display_fixed {
    ($name:ident) => {
        impl<const FRAC: u32> fmt::Display for $name<FRAC> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt_fixed_i128(f, self.to_bits() as i128, FRAC)
            }
        }
    };
}

use crate::{FixedI8, FixedI16, FixedI32, FixedI64, FixedU8, FixedU16, FixedU32, FixedU64};

impl_display_fixed!(FixedI8);
impl_display_fixed!(FixedU8);
impl_display_fixed!(FixedI16);
impl_display_fixed!(FixedU16);
impl_display_fixed!(FixedI32);
impl_display_fixed!(FixedU32);
impl_display_fixed!(FixedI64);
impl_display_fixed!(FixedU64);
