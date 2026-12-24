//! Player UUIDs as people type and read them.

/// The groups of the written form, in hex digits.
const GROUPS: [usize; 5] = [8, 4, 4, 4, 12];

/// A UUID with or without its hyphens. A player's name is never that long.
pub fn parse(text: &str) -> Option<u128> {
    let groups: Vec<usize> = text.split('-').map(str::len).collect();
    let digits: String = text.chars().filter(|&c| c != '-').collect();
    let written = groups == GROUPS || groups == [32];
    // `from_str_radix` alone would take a leading `+`.
    if !written || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u128::from_str_radix(&digits, 16).ok()
}

/// The written form, with hyphens.
pub fn format(id: u128) -> String {
    let mut text = format!("{id:032x}");
    let mut at = 0;
    for group in &GROUPS[..4] {
        at += group;
        text.insert(at, '-');
        at += 1;
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: u128 = 0x069a_79f4_44e9_4726_a5be_fca9_0e38_aaf5;
    const WRITTEN: &str = "069a79f4-44e9-4726-a5be-fca90e38aaf5";

    #[test]
    fn written_forms_are_read_back() {
        assert_eq!(format(ID), WRITTEN);
        assert_eq!(parse(WRITTEN), Some(ID));
        assert_eq!(parse(&WRITTEN.to_uppercase()), Some(ID));
        assert_eq!(parse("069a79f444e94726a5befca90e38aaf5"), Some(ID));
        assert_eq!(parse(&format(0)), Some(0));
    }

    #[test]
    fn names_and_half_ids_are_not_uuids() {
        for text in [
            "Notch",
            "",
            "069a79f4",
            "069a79f4-44e9-4726-a5be-fca90e38aaf",
            "069a79f444e9-4726-a5be-fca90e38aaf5",
            "+69a79f444e94726a5befca90e38aaf5",
            "g69a79f444e94726a5befca90e38aaf5",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }
}
