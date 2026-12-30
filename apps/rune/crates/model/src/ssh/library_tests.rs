use super::{Profile, group_hosts, matches_host_query, parse_tags};

fn host(id: &str, group: Option<&str>, tags: &[&str], favorite: bool) -> Profile {
    Profile {
        id: id.into(),
        name: id.into(),
        host: format!("{id}.example"),
        port: 22,
        username: "deploy".into(),
        auth_method: "password".into(),
        group: group.map(str::to_owned),
        tags: (!tags.is_empty()).then(|| tags.iter().map(|t| (*t).to_owned()).collect()),
        favorite,
        ..Profile::default()
    }
}

#[test]
fn favorites_come_first_then_groups_then_the_rest_each_sorted() {
    let profiles = vec![
        host("web", Some("Production"), &["nginx"], false),
        host("db", Some("Production"), &[], false),
        host("lab", None, &[], false),
        host("bastion", Some("Production"), &[], true),
    ];
    let sections: Vec<(String, Vec<String>)> = group_hosts(&profiles)
        .into_iter()
        .map(|s| (s.title, s.hosts.into_iter().map(|h| h.id).collect()))
        .collect();
    assert_eq!(
        sections,
        vec![
            ("Favorites".into(), vec!["bastion".into()]),
            ("Production".into(), vec!["db".into(), "web".into()]),
            ("Other hosts".into(), vec!["lab".into()]),
        ]
    );
}

#[test]
fn a_lone_ungrouped_section_is_all_hosts() {
    let titles: Vec<String> = group_hosts(&[host("a", Some("  "), &[], false)])
        .into_iter()
        .map(|s| s.title)
        .collect();
    assert_eq!(titles, vec!["All hosts".to_owned()]);
}

#[test]
fn search_matches_name_address_user_group_and_tags() {
    let web = host("web", Some("Production"), &["nginx"], false);
    for query in ["WEB", "web.example", "deploy@web", "product", "nginx", ""] {
        assert!(matches_host_query(&web, query), "{query}");
    }
    assert!(!matches_host_query(&web, "mysql"));
}

#[test]
fn tags_split_on_commas_and_drop_blanks_and_duplicates() {
    assert_eq!(
        parse_tags(" prod, web, prod , ,"),
        vec!["prod".to_owned(), "web".to_owned()]
    );
    assert!(parse_tags("  , ").is_empty());
}
