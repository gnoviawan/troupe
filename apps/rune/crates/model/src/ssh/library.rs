//! Host library grouping and search (`SSHHostsView`'s `groupHosts` and `matchesHostQuery`,
//! and `parseTags` from `lib/ssh-host-form.ts`). Pure data: the view keeps the query.

use std::collections::BTreeMap;

use super::Profile;

/// One section of the host library.
#[derive(Clone, Debug, PartialEq)]
pub struct HostSection {
    pub key: String,
    pub title: String,
    pub hosts: Vec<Profile>,
}

/// `matchesHostQuery`: name, address, `user@host`, group and tags. An empty query matches all.
#[must_use]
pub fn matches_host_query(profile: &Profile, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let mut values = vec![
        profile.name.to_lowercase(),
        profile.host.to_lowercase(),
        profile.username.to_lowercase(),
        format!("{}@{}", profile.username, profile.host).to_lowercase(),
        profile.group.clone().unwrap_or_default().to_lowercase(),
    ];
    if let Some(tags) = &profile.tags {
        values.extend(tags.iter().map(|tag| tag.to_lowercase()));
    }
    values.iter().any(|value| value.contains(&q))
}

/// `groupHosts`: favorites first, then one section per group, then ungrouped hosts.
/// A favorite is listed only under Favorites. Names and group titles are sorted.
#[must_use]
pub fn group_hosts(profiles: &[Profile]) -> Vec<HostSection> {
    let by_name = |hosts: &mut [Profile]| hosts.sort_by(|a, b| a.name.cmp(&b.name));
    let mut sections = Vec::new();
    let mut favorites: Vec<Profile> = profiles.iter().filter(|p| p.favorite).cloned().collect();
    by_name(&mut favorites);
    if !favorites.is_empty() {
        sections.push(HostSection {
            key: "favorites".into(),
            title: "Favorites".into(),
            hosts: favorites,
        });
    }
    let mut groups: BTreeMap<String, Vec<Profile>> = BTreeMap::new();
    for profile in profiles.iter().filter(|p| !p.favorite) {
        let group = profile.group.as_deref().unwrap_or("").trim().to_owned();
        groups.entry(group).or_default().push(profile.clone());
    }
    let ungrouped = groups.remove("");
    for (group, mut hosts) in groups {
        by_name(&mut hosts);
        sections.push(HostSection {
            key: format!("group:{group}"),
            title: group,
            hosts,
        });
    }
    if let Some(mut hosts) = ungrouped {
        by_name(&mut hosts);
        let title = if sections.is_empty() {
            "All hosts"
        } else {
            "Other hosts"
        };
        sections.push(HostSection {
            key: "ungrouped".into(),
            title: title.into(),
            hosts,
        });
    }
    sections
}

/// `parseTags`: comma-separated, trimmed, with duplicates dropped. Order is kept.
#[must_use]
pub fn parse_tags(text: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for raw in text.split(',') {
        let tag = raw.trim();
        if !tag.is_empty() && !seen.iter().any(|kept: &String| kept == tag) {
            seen.push(tag.to_owned());
        }
    }
    seen
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
