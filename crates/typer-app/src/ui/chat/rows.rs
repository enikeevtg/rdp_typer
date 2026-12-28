//! Высота поля ввода в строках: от двух до восьми, дальше прокрутка.
//!
//! Саму высоту считает `TextareaState` (`auto_grow`); здесь только границы и
//! чистая функция подсчёта видимых строк — порт `InputTextView.preferredHeight`,
//! чтобы правило «растёт по мере ввода, включая переносы по ширине» было
//! проверяемо без окна.

/// Минимум видимых строк.
pub const MIN_ROWS: usize = 2;
/// Максимум видимых строк, дальше поле прокручивается.
pub const MAX_ROWS: usize = 8;

/// Сколько строк займёт `text` при `columns` знаках в строке (переносы по
/// ширине считаются), в пределах `MIN_ROWS..=MAX_ROWS`.
#[cfg_attr(not(test), allow(dead_code))] // в работе высоту считает `TextareaState`
pub fn visible_rows(text: &str, columns: usize) -> usize {
    let columns = columns.max(1);
    // `split('\n')` даёт пустую последнюю строку после завершающего перевода
    // строки: курсор стоит на ней, поэтому она занимает место.
    let rows: usize = text
        .split('\n')
        .map(|line| line.chars().count().div_ceil(columns).max(1))
        .sum();
    rows.clamp(MIN_ROWS, MAX_ROWS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_height_grows_for_newlines_and_wrapped_text_within_limits() {
        let empty = visible_rows("", 40);
        let two = visible_rows("one\ntwo", 40);
        let three = visible_rows("one\ntwo\n", 40);
        let eight = visible_rows(&format!("{}line", "line\n".repeat(7)), 40);
        let many = visible_rows(&"line\n".repeat(50), 40);
        assert_eq!(empty, MIN_ROWS);
        assert_eq!(empty, two);
        assert!(three > two);
        assert!(eight > three);
        assert_eq!(eight, MAX_ROWS);
        assert_eq!(many, eight);
        assert!(visible_rows(&"text ".repeat(25), 10) > empty);
    }
}
