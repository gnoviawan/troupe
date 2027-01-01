use super::*;
use rune::{Env, Runtime};

#[test]
fn project_colours_follow_their_names_and_fall_back_to_gray() {
    let t = theme::tokens("termul", true);
    assert_eq!(project_color(t, "blue"), t.colors.project_blue);
    assert_eq!(project_color(t, "orange"), t.colors.project_orange);
    assert_eq!(project_color(t, "teal"), t.colors.project_gray);
}

#[test]
fn the_mark_is_a_square_icon() {
    assert_eq!(TROUPE_MARK.view, 569.0);
    assert!(TROUPE_MARK.body.contains("currentColor"));
}

/// The launcher question in a pane `width` wide, inset 20 px a side as both launchers inset it
/// (`px-5`): its presented rect.
fn question_at(width: f32, project: &str) -> [f32; 4] {
    fn view(project: &String, _: &mut rune::Cx<String>) -> rune::El {
        let t = theme::tokens("termul", true);
        rune::col().w_full().h_full().px(20.0).child(launcher_heading(t, project))
    }
    let mut rt = rune::Runtime::new(project.to_owned(), view, (width, 640.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements().into_iter().find(|e| e.role == "heading").expect("the launcher question").rect
}

/// `break-words text-center`: on a 320 px phone the question wraps onto a second centred line
/// inside the pane's inset instead of running past the screen's edges.
#[test]
fn the_launcher_question_wraps_inside_a_320_px_phone() {
    let narrow = question_at(320.0, "alpha");
    assert_eq!(narrow[3], 56.0, "two 28 px lines at 320 px: {narrow:?}");
    assert!(narrow[0] >= 20.0 && narrow[0] + narrow[2] <= 300.0, "inside the 20 px inset: {narrow:?}");
    let long = question_at(320.0, "a-project-name-with-no-spaces-at-all");
    assert!(long[0] + long[2] <= 300.0 && long[3] >= 84.0, "a long name breaks inside the word: {long:?}");
    let wide = question_at(1280.0, "alpha");
    assert_eq!(wide[3], 28.0, "one line on a desktop pane: {wide:?}");
}

fn header_rects(collapsed: bool, lights: f32) -> Vec<(String, [f32; 4])> {
    fn view(&(collapsed, lights): &(bool, f32), _: &mut rune::Cx<(bool, f32)>) -> rune::El {
        let t = theme::tokens("termul", true);
        let toggle = (!collapsed).then(|| rune::el().key("toggle").w(28.0).h(28.0));
        rail_header(t, collapsed, toggle, lights)
    }
    let mut rt = Runtime::new((collapsed, lights), view, (248.0, TOP_ROW), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements().into_iter().filter_map(|e| e.key.map(|k| (k.to_string(), e.rect))).collect()
}

fn rect_of(rects: &[(String, [f32; 4])], key: &str) -> Option<[f32; 4]> {
    rects.iter().find(|(k, _)| k == key).map(|(_, r)| *r)
}

#[test]
fn the_expanded_header_puts_the_mark_clear_of_the_traffic_lights() {
    // macOS 26: three 14 pt lights on a 23 pt pitch from x = 22 end at x = 82.
    let rects = header_rects(false, 82.0);
    assert_eq!(rect_of(&rects, "rail-traffic-lights"), Some([0.0, 0.0, 86.0, 44.0]));
    let mark = rect_of(&rects, "rail-header-mark").expect("the mark");
    assert_eq!(mark[0], 86.0, "4 pt after the lights");
    assert_eq!(mark[2], 28.0);
    let toggle = rect_of(&rects, "toggle").expect("the toggle");
    assert_eq!(toggle[0] + toggle[2], 248.0 - 16.0, "the toggle keeps its 16 pt from the edge");
}

#[test]
fn without_traffic_lights_or_collapsed_the_mark_centres_on_the_icon_column() {
    for (collapsed, lights) in [(false, 0.0), (true, 0.0), (true, 82.0)] {
        let rects = header_rects(collapsed, lights);
        assert_eq!(rect_of(&rects, "rail-traffic-lights"), None);
        let mark = rect_of(&rects, "rail-header-mark").expect("the mark");
        assert_eq!([mark[0], mark[2]], [0.0, COLLAPSED_RAIL], "collapsed {collapsed}, lights {lights}");
    }
}

/// Given the toggle while collapsed (and no traffic lights), the header shows it on the icon
/// column in the mark's place, so the control that expands the rail stays in the rail.
#[test]
fn a_collapsed_header_given_the_toggle_keeps_it_on_the_icon_column() {
    fn view(&(collapsed, lights): &(bool, f32), _: &mut rune::Cx<(bool, f32)>) -> rune::El {
        let t = theme::tokens("termul", true);
        rail_header(t, collapsed, Some(rune::el().key("toggle").w(28.0).h(28.0)), lights)
    }
    let rects = |collapsed: bool, lights: f32| {
        let mut rt = Runtime::new((collapsed, lights), view, (COLLAPSED_RAIL, TOP_ROW), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.elements().into_iter().filter_map(|e| e.key.map(|k| (k.to_string(), e.rect))).collect::<Vec<_>>()
    };
    let collapsed = rects(true, 0.0);
    let toggle = rect_of(&collapsed, "toggle").expect("the toggle");
    assert_eq!(toggle[0] + toggle[2] / 2.0, COLLAPSED_RAIL / 2.0, "centred on the icon column");
    assert_eq!(toggle[1] + toggle[3] / 2.0, TOP_ROW / 2.0, "on the top row's centre");
    assert_eq!(rect_of(&collapsed, "rail-header-mark"), None, "in the mark's place");
    // With the lights over the header, the mark stays and the caller keeps its own toggle.
    assert!(rect_of(&rects(true, 82.0), "rail-header-mark").is_some());
}

#[test]
fn the_traffic_lights_centre_on_the_top_row() {
    assert_eq!(TRAFFIC_LIGHTS.1 + 14.0 / 2.0, TOP_ROW / 2.0);
    assert_eq!(mac_titlebar().traffic_lights_origin(), Some(TRAFFIC_LIGHTS));
    assert_eq!(mac_titlebar().height(), TOP_ROW);
}

/// A project row with a picked worktree keeps the project name, then the branch, as React's
/// `ProjectItem` does (`RailWorktreeBranch` sits after the name). A grown name starts from a
/// zero basis and would vanish, leaving only the branch.
fn worktree_row_texts() -> Vec<(String, [f32; 4])> {
    fn view(_: &(), _: &mut rune::Cx<()>) -> rune::El {
        let t = theme::tokens("termul", true);
        let icon = rune::el().w(16.0).h(16.0);
        project_row(t, "alpha", icon, true, false, None, Some("chat/alpha"), None, |_: &mut ()| {})
    }
    // A 30 px rail row (`rail::ROW`).
    let mut rt = Runtime::new((), view, (248.0, 30.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements()
        .into_iter()
        .filter_map(|e| {
            let rect = e.rect;
            e.text.map(|text| (text, rect))
        })
        .collect()
}

/// Hovered, a long branch gives way to the fold toggle, which stays clear of the row's actions.
#[test]
fn a_long_branch_ends_before_the_fold_toggle() {
    fn view(_: &(), _: &mut rune::Cx<()>) -> rune::El {
        let t = theme::tokens("termul", true);
        let fold = rune::el().key("fold").size(20.0, 24.0);
        let actions = super::RowActions { shown: true, fold: Some(fold) };
        let branch = "feature/a-branch-name-far-too-long-for-the-rail";
        project_row(t, "alpha", rune::el().w(16.0).h(16.0), true, false, None, Some(branch), Some(actions), |_: &mut ()| {})
    }
    let mut rt = Runtime::new((), view, (248.0, 30.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let elements = rt.elements();
    let find = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
    let fold = find("fold").rect;
    let pick = find("worktree-branch-faded");
    let end = |r: [f32; 4]| r[0] + r[2];
    for e in elements.iter().filter(|e| e.path.starts_with(&pick.path)) {
        assert!(end(e.rect) <= fold[0] + 0.5, "the branch ends before the toggle: {:?} {fold:?}", e.rect);
    }
    let name = find("rail-project-name-faded");
    let alpha = elements.iter().find(|e| e.path.starts_with(&name.path) && e.text.as_deref() == Some("alpha")).expect("the name");
    assert!(alpha.rect[2] > 20.0, "the short name stays whole: {:?}", alpha.rect);
    assert!(end(fold) <= end(name.rect) - super::rail::ROW_ACTIONS_CLEAR + 0.5, "clear of the actions: {fold:?}");
}

#[test]
fn a_picked_worktree_row_keeps_the_project_name_before_the_branch() {
    let texts = worktree_row_texts();
    let (_, name) = texts.iter().find(|(text, _)| text == "alpha").expect("the project name");
    let (_, branch) = texts.iter().find(|(text, _)| text == "chat/alpha").expect("the branch");
    assert!(name[2] > 0.0, "the name keeps a width: {texts:?}");
    assert!(branch[2] > 0.0, "the branch keeps a width: {texts:?}");
    assert!(name[0] + name[2] <= branch[0], "the name sits before the branch: {texts:?}");
}

#[test]
fn only_a_picked_colour_tints_the_project_tile() {
    for (theme, dark) in [("termul", true), ("termul-light", false)] {
        let t = theme::tokens(theme, dark);
        assert_eq!(project_avatar_fill(t, "green"), Some(t.colors.project_avatar_green));
        // Blue is what every project starts with; `amber` is a name the palette does not have.
        for color in ["blue", "gray", "amber", ""] {
            assert_eq!(project_avatar_fill(t, color), None, "{theme}/{color}: stays neutral");
        }
    }
}

#[test]
fn the_monogram_is_the_first_grapheme_upper_cased() {
    assert_eq!(project_monogram("troupe"), "T");
    assert_eq!(project_monogram("  spaced"), "S");
    assert_eq!(project_monogram("élan"), "É");
    assert_eq!(project_monogram("e\u{301}cole"), "E\u{301}", "a combining mark stays with its letter");
    assert_eq!(project_monogram(""), "?");
    assert_eq!(project_monogram_size(16.0), 11.0);
    assert_eq!(project_monogram_size(40.0), 28.0);
    assert_eq!(project_monogram_size(8.0), 8.0);
}

/// The open chat row and the open tab stand out from the rail, and the row's quiet text still
/// reads on them (WCAG AA).
#[test]
fn the_open_row_stands_out_and_its_age_reads_on_every_dark_theme() {
    let ratio = |a: rune::Color, b: rune::Color| {
        let (a, b) = (a.luminance(), b.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    };
    for t in theme::all().iter().filter(|t| t.dark) {
        let c = &t.colors;
        assert!(ratio(c.rail_keycap_fill, c.rail_ground) >= 1.25, "{}: {}", t.id, ratio(c.rail_keycap_fill, c.rail_ground));
        let age = ratio(age_ink(t, true), c.rail_keycap_fill);
        assert!(age >= 4.5, "{}: {age}", t.id);
    }
}
