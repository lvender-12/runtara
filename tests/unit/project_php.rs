use super::*;

#[test]
fn validates_sizes_and_extensions() {
    assert!(validate_php_size("256M").is_ok());
    assert!(validate_php_size("2G").is_ok());
    assert!(validate_php_size("big").is_err());
    assert!(validate_extension_name("mysqli").is_ok());
    assert!(validate_extension_name("../x").is_err());
}

#[test]
fn accepts_all_supported_size_units_and_rejects_suffixes_or_whitespace_only() {
    for value in ["0B", "64K", "256m", "2G", "512"] {
        assert!(validate_php_size(value).is_ok(), "{value}");
    }
    for value in ["", "   ", "1T", "-1M", "1.5G", "MB"] {
        assert!(validate_php_size(value).is_err(), "{value}");
    }
}

#[test]
fn extension_names_must_be_plain_identifiers() {
    for value in ["mysqli", "pdo_mysql", "xdebug-3"] {
        assert!(validate_extension_name(value).is_ok(), "{value}");
    }
    for value in ["", "../x", "foo.dll", "bad name"] {
        assert!(validate_extension_name(value).is_err(), "{value}");
    }
}
