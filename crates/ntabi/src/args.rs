//! Linha de comando.

/// Separa a linha de comando pelas regras documentadas da Microsoft: aspas agrupam, e
/// barras invertidas só são especiais antes de aspas. Chama `emit` com cada unidade e
/// `None` no fim de cada argumento.
pub fn split<T: Copy + From<u8> + PartialEq>(line: &[T], mut emit: impl FnMut(Option<T>)) {
    let mut i = 0;
    let [zero, space, tab, quote, slash] = [0, b' ', b'\t', b'"', b'\\'].map(T::from);
    let at = |i: usize| line.get(i).copied().unwrap_or(zero);
    let blank = |c: T| c == space || c == tab;
    loop {
        while blank(at(i)) {
            i += 1;
        }
        if at(i) == zero {
            return;
        }
        let mut quoted = false;
        while at(i) != zero && (quoted || !blank(at(i))) {
            let mut slashes = 0;
            while at(i) == slash {
                slashes += 1;
                i += 1;
            }
            if at(i) == quote {
                (0..slashes / 2).for_each(|_| emit(Some(slash)));
                if slashes % 2 == 1 {
                    emit(Some(quote));
                } else if quoted && at(i + 1) == quote {
                    // Duas aspas dentro de aspas valem uma.
                    emit(Some(quote));
                    i += 1;
                } else {
                    quoted = !quoted;
                }
                i += 1;
            } else {
                (0..slashes).for_each(|_| emit(Some(slash)));
                if slashes == 0 {
                    emit(Some(at(i)));
                    i += 1;
                }
            }
        }
        emit(None);
    }
}
