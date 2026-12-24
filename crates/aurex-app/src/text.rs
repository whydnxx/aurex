//! Filling values into texts.

/// Puts values in the places marked {0}, {1} and so on.
pub fn fill(s: &str, values: &[&str]) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    let mut rest = s;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let n = rest[i + 1..].chars().next().and_then(|c| c.to_digit(10)).map(|n| n as usize);
        match n.and_then(|n| values.get(n)) {
            Some(v) => {
                out.push_str(v);
                rest = &rest[(i + 3).min(rest.len())..];
            }
            None => {
                out.push('{');
                rest = &rest[i + 1..];
            }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_go_in_once() {
        assert_eq!(fill("{0} to {1}", &["a{1}", "b"]), "a{1} to b");
    }
}
