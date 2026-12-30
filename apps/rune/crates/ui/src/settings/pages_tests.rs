use super::{APP_PAGES, Owner, PROJECT_PAGES, Page, resolve_app_page};

fn react_page_id(file: &str, name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../src/renderer/components/settings").join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let rest = text.split(&format!("export const {name} = '")).nth(1).unwrap_or_else(|| panic!("{name}"));
    rest.split('\'').next().unwrap_or_default().to_owned()
}

/// The `id: '...'` of each page entry in a `categories.tsx`, in file order. React's Remote
/// access and Privacy pages write theirs as `REMOTE_ACCESS_PAGE_ID` and `PRIVACY_PAGE_ID`.
fn ids_in(file: &str) -> Vec<String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../src/renderer/pages")
        .join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let list = text.split("SettingsCategory[] = [").nth(1).expect("the page list");
    let list = list.split("\n]").next().expect("its end");
    list.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.starts_with("id: REMOTE_ACCESS_PAGE_ID") {
                return Some(react_page_id("remote-access/remote-access-copy.ts", "REMOTE_ACCESS_PAGE_ID"));
            }
            if line.starts_with("id: PRIVACY_PAGE_ID") {
                return Some(react_page_id("privacy/privacy-copy.ts", "PRIVACY_PAGE_ID"));
            }
            Some(line.strip_prefix("id: '")?.split('\'').next().unwrap_or_default().to_owned())
        })
        .collect()
}

fn listed(pages: &[Page]) -> Vec<String> {
    pages.iter().map(|p| p.id.to_owned()).collect()
}

#[test]
fn every_app_page_is_listed() {
    assert_eq!(listed(&APP_PAGES), ids_in("app-preferences/categories.tsx"));
}

#[test]
fn every_project_page_is_listed() {
    assert_eq!(listed(&PROJECT_PAGES), ids_in("project-settings/categories.tsx"));
}

#[test]
fn the_browser_pages_are_drawn_here() {
    for pages in [&APP_PAGES[..], &PROJECT_PAGES[..]] {
        let browser = pages.iter().find(|p| p.id == "browser").expect("a browser page");
        assert_eq!(browser.owner, Owner::Here);
    }
}

#[test]
fn old_page_ids_open_their_new_page() {
    assert_eq!(resolve_app_page("updates"), "about");
    assert_eq!(resolve_app_page("shell"), "terminal");
    assert_eq!(resolve_app_page("skills"), "skills");
    // Settings > Troupe Connect became Remote access (#2840); old links still open it.
    assert_eq!(resolve_app_page("troupe-connect"), "remote-access");
}
