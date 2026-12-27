//! Permissões escritas como texto (SDDL), na forma binária que o Windows usa. O disco de
//! dados é FAT32, que não guarda permissões: como no Windows, elas são aceitas e não têm
//! efeito.

use crate::*;

const MAX: usize = 1024;
const INVALID: u32 = 1336; // ERROR_INVALID_ACL

/// Monta o resultado em ordem.
struct Out {
    data: [u8; MAX],
    len: usize,
}
impl Out {
    fn put(&mut self, b: &[u8]) -> Option<()> {
        self.data.get_mut(self.len..self.len + b.len())?.copy_from_slice(b);
        self.len += b.len();
        Some(())
    }
    fn set(&mut self, at: usize, b: &[u8]) {
        self.data[at..at + b.len()].copy_from_slice(b);
    }
    fn sid(&mut self, name: &[u8]) -> Option<()> {
        let known: &[u32] = match name {
            b"WD" => &[1, 0],
            b"CO" => &[3, 0],
            b"CG" => &[3, 1],
            b"OW" => &[3, 4],
            b"AU" => &[5, 11],
            b"SY" => &[5, 18],
            b"LS" => &[5, 19],
            b"NS" => &[5, 20],
            b"BA" => &[5, 32, 544],
            b"BU" => &[5, 32, 545],
            _ => return self.sid_numbers(name.strip_prefix(b"S-1-")?),
        };
        self.sid_parts(known.iter().copied())
    }
    fn sid_numbers(&mut self, text: &[u8]) -> Option<()> {
        let mut parts = [0; 16];
        let mut n = 0;
        for t in text.split(|&c| c == b'-') {
            *parts.get_mut(n)? = core::str::from_utf8(t).ok()?.parse().ok()?;
            n += 1;
        }
        self.sid_parts(parts[..n].iter().copied())
    }
    /// O primeiro número é a autoridade.
    fn sid_parts(&mut self, mut parts: impl ExactSizeIterator<Item = u32>) -> Option<()> {
        let count = parts.len().checked_sub(1)? as u8;
        self.put(&[1, count, 0, 0])?;
        self.put(&parts.next()?.to_be_bytes())?;
        parts.try_for_each(|p| self.put(&p.to_le_bytes()))
    }
    /// `(tipo;herança;direitos;;;quem)`.
    fn entry(&mut self, text: &[u8]) -> Option<()> {
        let mut parts = text.split(|&c| c == b';');
        let mut next = || parts.next();
        let kind = match next()? {
            b"A" => 0,
            b"D" => 1,
            _ => return None,
        };
        let flags = pairs(next()?, |p| {
            Some(match p {
                b"OI" => 1,
                b"CI" => 2,
                b"NP" => 4,
                b"IO" => 8,
                b"ID" => 0x10,
                _ => return None,
            })
        })?;
        let rights = next()?;
        let mask = match rights.strip_prefix(b"0x") {
            Some(hex) => u32::from_str_radix(core::str::from_utf8(hex).ok()?, 16).ok()?,
            None => pairs(rights, |p| {
                Some(match p {
                    b"FA" => 0x1f_01ff,
                    b"FR" => 0x12_0089,
                    b"FW" => 0x12_0116,
                    b"FX" => 0x12_00a0,
                    b"GA" => 1 << 28,
                    b"GX" => 1 << 29,
                    b"GW" => 1 << 30,
                    b"GR" => 1 << 31,
                    b"SD" => 1 << 16,
                    b"RC" => 1 << 17,
                    b"WD" => 1 << 18,
                    b"WO" => 1 << 19,
                    _ => return None,
                })
            })?,
        };
        if !next()?.is_empty() || !next()?.is_empty() {
            return None; // regras por tipo de objeto
        }
        let at = self.len;
        self.put(&[kind, flags as u8, 0, 0])?;
        self.put(&mask.to_le_bytes())?;
        self.sid(next()?)?;
        self.set(at + 2, &((self.len - at) as u16).to_le_bytes());
        Some(())
    }
}
/// Soma os valores de nomes de duas letras.
fn pairs(text: &[u8], value: impl Fn(&[u8]) -> Option<u32>) -> Option<u32> {
    let mut all = text.chunks(2);
    all.try_fold(0, |sum, p| Some(sum | value(p)?))
}

/// `O:dono G:grupo D:marcas(regra)(regra)...`.
fn convert(text: &[u8]) -> Option<Out> {
    let mut out = Out { data: [0; MAX], len: 0 };
    out.put(&[0; 20])?;
    let mut control = 0x8000u16; // tudo em um só bloco
    let mut at = 0;
    while at < text.len() {
        let section = *text.get(at)?;
        if text.get(at + 1) != Some(&b':') {
            return None;
        }
        at += 2;
        // Vai até o próximo `X:` fora de parênteses.
        let end = (at..text.len()).find(|&i| text.get(i + 1) == Some(&b':')).unwrap_or(text.len());
        let body = &text[at..end];
        at = end;
        out.len = out.len.next_multiple_of(4);
        let start = out.len;
        let slot = match section {
            b'O' => 4,
            b'G' => 8,
            b'D' => 16,
            _ => return None,
        };
        if section != b'D' {
            out.sid(body)?;
        } else {
            let marks = body.iter().position(|&c| c == b'(').unwrap_or(body.len());
            control |= 4;
            let mut rest = &body[..marks];
            while !rest.is_empty() {
                let (bit, n) = match rest {
                    [b'P', ..] => (0x1000, 1),
                    [b'A', b'I', ..] => (0x400, 2),
                    [b'A', b'R', ..] => (0x100, 2),
                    _ => return None,
                };
                control |= bit;
                rest = &rest[n..];
            }
            out.put(&[2, 0, 0, 0, 0, 0, 0, 0])?;
            let mut count = 0u16;
            let mut rest = &body[marks..];
            while !rest.is_empty() {
                let close = rest.iter().position(|&c| c == b')')?;
                out.entry(rest[..close].strip_prefix(b"(")?)?;
                count += 1;
                rest = &rest[close + 1..];
            }
            out.set(start + 2, &((out.len - start) as u16).to_le_bytes());
            out.set(start + 4, &count.to_le_bytes());
        }
        out.set(slot, &(start as u32).to_le_bytes());
    }
    out.set(0, &[1, 0]);
    out.set(2, &control.to_le_bytes());
    Some(out)
}

/// O bloco devolvido é liberado com `LocalFree`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
    text: *const u16,
    revision: u32,
    out: *mut *mut u8,
    size: *mut u32,
) -> i32 {
    // SAFETY: contrato da função.
    unsafe {
        let mut bytes = [0u8; MAX];
        let mut n = 0;
        for &c in wstr(text).iter().filter(|&&c| c != u16::from(b' ')) {
            let Some(b) = bytes.get_mut(n) else { return fail(INVALID) };
            *b = u8::try_from(c).unwrap_or(0);
            n += 1;
        }
        let Some(made) = convert(&bytes[..n]).filter(|_| revision == 1) else { return fail(INVALID) };
        let p = RtlAllocateHeap(0, 0, made.len);
        if p.is_null() {
            return fail(8);
        }
        memcpy(p, made.data.as_ptr(), made.len);
        out.write(p);
        if !size.is_null() {
            size.write(made.len as u32);
        }
    }
    1
}
