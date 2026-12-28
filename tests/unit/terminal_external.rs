use super::*;

#[test]
fn powershell_command_uses_quoted_literals_for_paths_with_quotes() {
    let root = Path::new("C:\\Runtara's Files");
    let path = OsString::from("C:\\Runtara's Files\\bin\\php;C:\\Windows\\System32");
    let command = powershell_command(root, &path, &BTreeMap::new())
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        command,
        "$env:PATH = 'C:\\Runtara''s Files\\bin\\php;C:\\Windows\\System32'; Set-Location -LiteralPath 'C:\\Runtara''s Files'"
    );
}
