#![cfg_attr(not(windows), allow(dead_code))]

//! The command behind an app as one line of text, for the Manage window's
//! *View…*. Only ever shown or copied: launching passes the target and its
//! arguments separately (see `win::launch`). Pure, so it can be unit-tested
//! off Windows.

/// `target` (quoted when it holds a space) followed by its arguments, as it
/// could be typed into Windows' *Run* box.
pub fn command_line(target: &str, args: &str) -> String {
    let (target, args) = (target.trim(), args.trim());
    let quoted = target.starts_with('"') || !target.contains(char::is_whitespace);
    let mut line = if quoted { target.to_string() } else { format!("\"{target}\"") };
    if !args.is_empty() {
        line.push(' ');
        line.push_str(args);
    }
    line
}

/// What stands for an Apps folder item when Windows names no program for it
/// (a Store app): the address itself when it is a link, or its place in the
/// Apps folder.
pub fn apps_folder_target(parsing_name: &str) -> String {
    if parsing_name.contains("://") { parsing_name.to_string() } else { format!("shell:AppsFolder\\{parsing_name}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_app_command() {
        assert_eq!(
            command_line(
                r"C:\Program Files\Google\Chrome\Application\chrome_proxy.exe",
                " --profile-directory=Default --app-id=abc"
            ),
            r#""C:\Program Files\Google\Chrome\Application\chrome_proxy.exe" --profile-directory=Default --app-id=abc"#
        );
    }

    #[test]
    fn quotes_only_when_needed() {
        assert_eq!(command_line(r"C:\Windows\notepad.exe", ""), r"C:\Windows\notepad.exe");
        assert_eq!(command_line("ms-settings:display", "  "), "ms-settings:display");
        assert_eq!(command_line(r#""C:\My Apps\a.exe""#, "/s"), r#""C:\My Apps\a.exe" /s"#);
    }

    #[test]
    fn store_apps_and_links() {
        assert_eq!(
            apps_folder_target("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
            r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"
        );
        assert_eq!(apps_folder_target("https://example.com/help"), "https://example.com/help");
    }
}
