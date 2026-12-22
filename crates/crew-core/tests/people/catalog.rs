use std::collections::HashSet;

use crew_core::catalog::{CATALOG, SPECIALISTS, is_app, specialist_named};

#[test]
fn every_listed_agent_can_be_added_by_name() {
    assert_eq!((SPECIALISTS.len(), CATALOG["teams"].as_array().unwrap().len()), (15, 6));
    let names: HashSet<_> = SPECIALISTS.iter().map(|spec| &spec.name).collect();
    assert_eq!(names.len(), 15);
    for spec in SPECIALISTS.iter() {
        assert_eq!(specialist_named(&spec.name).unwrap().title, spec.title);
        assert!(spec.apps.iter().all(|a| is_app(a)), "{}", spec.name);
        assert!(CATALOG["faces"].as_array().unwrap().iter().any(|face| *face == *spec.face), "{}", spec.name);
    }
    assert!(!is_app("Unlisted") && specialist_named("Unlisted").is_none());
}
