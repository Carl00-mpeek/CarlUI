//! Bu modül "tarih ve saat işlevleri" sorununu çözüyor.

use super::*;

pub(super) fn call(name: &str, args: &[Expr], ctx: &mut dyn Ctx) -> Result<Val, Val> {
    match name {
        "TODAY" | "NOW" => {
            let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
            let d = numfmt::serial(t.wYear as i64, t.wMonth as u32, t.wDay as u32);
            let frac = (t.wHour as f64 * 3600.0 + t.wMinute as f64 * 60.0 + t.wSecond as f64) / 86_400.0;
            Ok(Val::Num(if name == "NOW" { d + frac } else { d }))
        }
        "DATE" => {
            let (y, m, d) = (num(&arg(args, 0, ctx))?.trunc() as i64, num(&arg(args, 1, ctx))?.trunc() as i64, num(&arg(args, 2, ctx))?.trunc());
            let y = if (0..1900).contains(&y) { y + 1900 } else { y };
            // Taşan ay yıla, taşan gün aya eklenir (DATE(2024;13;1) = 2025-01-01).
            let (y, m) = (y + (m - 1).div_euclid(12), (m - 1).rem_euclid(12) as u32 + 1);
            if !(0..=9999).contains(&y) {
                return Err(Val::Err("#NUM!".into()));
            }
            Ok(Val::Num(numfmt::serial(y, m, 1) + d - 1.0))
        }
        "YEAR" | "MONTH" | "DAY" => {
            let n = num(&arg(args, 0, ctx))?;
            let (y, m, d) = numfmt::ymd(n, false);
            Ok(Val::Num(match name {
                "YEAR" => y as f64,
                "MONTH" => m as f64,
                _ => d as f64,
            }))
        }
        "WEEKDAY" => {
            let n = num(&arg(args, 0, ctx))?.floor() as i64;
            let kind = if args.len() > 1 { num(&arg(args, 1, ctx))? as i64 } else { 1 };
            // Seri 1 (1900-01-01) Pazar sayılır (Excel'in 1900 hatasıyla uyumlu).
            let sun0 = (n - 1).rem_euclid(7);
            Ok(Val::Num(match kind {
                2 => (sun0 + 6) % 7 + 1,
                3 => (sun0 + 6) % 7,
                _ => sun0 + 1,
            } as f64))
        }
        _ => Err(NOT_HERE),
    }
}
