//! Which programs belong to the same game? Only names of files and folders are compared, so it works on every system.

/// Everything that plain umu or Lutris starts has one of these classes. So there the class says nothing about the game.
const SHARED: [&str; 3] = ["", "steam_app_0", "steam_app_default"];

/// Can windows of different games have this class? `program`: the file of one of them. Wine takes the name of the file
/// as the class, and all games of one maker often have the same.
pub fn is_shared(class: &str, program: &str) -> bool {
    SHARED.contains(&class) || file_name(&plain(program)) == class.to_lowercase()
}

/// The files of one game lie together. True when this other program can't be a part of the game, for example a tool
/// that reads its text. Programs of Windows itself work for every game.
pub fn are_apart(game: &str, other: &str) -> bool {
    let folder = |path: &str| plain(path).rfind('/').map(|end| plain(path)[..=end].to_owned());
    let (Some(game), Some(other)) = (folder(game), folder(other)) else { return false };
    !game.starts_with(&other) && !other.starts_with(&game) && !other.contains("/windows/")
}

/// Is it the same file? Windows does not mind capital letters.
pub fn is_same(one: &str, other: &str) -> bool {
    plain(one) == plain(other)
}

/// The last part of a path, also of one from Windows.
pub fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// One way of writing for all paths. Wine shows the files of the computer as its drive Z, and Windows has a longer way of
/// writing for programs that want no limits.
fn plain(path: &str) -> String {
    let path = path.replace('\\', "/").to_lowercase();
    let path = path.strip_prefix("//?/").unwrap_or(&path);
    path.strip_prefix("z:").unwrap_or(path).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_from_elsewhere_is_no_part_of_the_game() {
        let game = "/vn/Snow/Game.exe";
        assert!(are_apart(game, "/tools/Textractor/x64/Textractor.exe"));
        assert!(are_apart(game, "Z:\\vn\\Rain\\Game.exe"), "another game of the same maker");
        assert!(are_apart(game, "/vn/Snow 2/Game.exe"), "a folder with a similar name");
        assert!(!are_apart(game, "z:\\VN\\snow\\tools\\Settings.exe"), "the game's own settings");
        assert!(!are_apart(game, "/vn/Launcher.exe"), "what starts it");
        assert!(!are_apart(game, "C:\\windows\\system32\\notepad.exe"));
        assert!(!are_apart(game, "/p/drive_c/windows/explorer.exe"));
        assert!(!are_apart(game, "Tool.exe") && !are_apart("", game), "nobody knows where they lie");
    }

    #[test]
    fn some_classes_say_nothing() {
        assert!(is_shared("steam_app_default", "/a/b.exe") && is_shared("", ""));
        assert!(is_shared("siglusengine.exe", "Z:\\a\\SiglusEngine.exe"));
        assert!(!is_shared("steam_app_333600", "/a/b.exe") && !is_shared("game.exe", "/a/b.exe"));
    }

    #[test]
    fn files_are_the_same_however_they_are_written() {
        assert!(is_same("Z:\\Games\\A.exe", "/games/a.EXE"));
        assert!(!is_same("C:\\a.exe", "/a.exe"));
        assert!(is_same("\\\\?\\C:\\a.exe", "C:\\A.exe"));
        assert_eq!((file_name("Z:\\a\\b.exe"), file_name("/a/b"), file_name("b")), ("b.exe", "b", "b"));
    }
}
