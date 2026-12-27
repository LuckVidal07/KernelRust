//! Datas do calendário gregoriano, em dias desde 1/1/1970.

/// Ano, mês (1 a 12) e dia. Conta em ciclos de 400 anos que começam em 1º de março, para
/// que o dia 29 de fevereiro seja sempre o último do ano.
pub fn from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let (era, d) = (shifted.div_euclid(146_097), shifted.rem_euclid(146_097));
    let year = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let in_year = d - (365 * year + year / 4 - year / 100);
    let m = (5 * in_year + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    (year + era * 400 + i64::from(month <= 2), month, in_year - (153 * m + 2) / 5 + 1)
}

pub fn days(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let (era, y) = (y.div_euclid(400), y.rem_euclid(400));
    let m = (month + 9) % 12;
    era * 146_097 + y * 365 + y / 4 - y / 100 + (153 * m + 2) / 5 + day - 1 - 719_468
}
