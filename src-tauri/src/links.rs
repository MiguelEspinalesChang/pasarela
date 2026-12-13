//! External links the UI may open. Only these fixed URLs: the webview never passes a URL.

pub const REPO_URL: &str = "https://github.com/MiguelEspinalesChang/pasarela";

/// Maps a link id from the UI to its URL; unknown ids are refused.
pub fn link_url(target: &str) -> Option<String> {
    match target {
        "repo" => Some(REPO_URL.to_string()),
        "issues" => Some(format!("{REPO_URL}/issues")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_links_map_to_the_project_on_github() {
        assert_eq!(
            link_url("repo").as_deref(),
            Some("https://github.com/MiguelEspinalesChang/pasarela")
        );
        assert_eq!(
            link_url("issues").as_deref(),
            Some("https://github.com/MiguelEspinalesChang/pasarela/issues")
        );
    }

    #[test]
    fn anything_else_is_refused() {
        for target in ["", "https://example.com", "file:///etc/passwd", "REPO"] {
            assert_eq!(link_url(target), None, "{target}");
        }
    }
}
