use ragamuffin::db::Store;
use ragamuffin::retrieve::retrieve_hits_with_embedding;

fn add_note(store: &mut Store, path: &str, text: &str, embedding: &[f32]) {
    let id = store
        .begin_note(path, path, "hash", 0)
        .expect("insert note");
    store
        .insert_chunk(id, "", 0, text, text, embedding)
        .expect("insert chunk");
}

#[test]
fn expected_sources_are_retrieved() {
    let mut store = Store::in_memory().expect("in-memory store");
    add_note(
        &mut store,
        "lore/mara.md",
        "Mara carries a brass key through the northern pass.",
        &[1.0, 0.0, 0.0],
    );
    add_note(
        &mut store,
        "lore/pass.md",
        "The northern pass is closed in winter.",
        &[0.0, 1.0, 0.0],
    );
    add_note(
        &mut store,
        "notes/unrelated.md",
        "A shopping list for the market.",
        &[0.0, 0.0, 1.0],
    );

    let cases: &[(&str, [f32; 3], &[&str])] = &[
        ("Mara brass key", [1.0, 0.0, 0.0], &["lore/mara.md"]),
        ("northern pass winter", [0.0, 1.0, 0.0], &["lore/pass.md"]),
    ];

    let mut expected_total = 0;
    let mut expected_recalled = 0;
    for (query, embedding, expected) in cases {
        let hits = retrieve_hits_with_embedding(&store, query, embedding, 6, &[])
            .expect("retrieval");
        let sources: Vec<&str> = hits.iter().map(|hit| hit.source.as_str()).collect();
        for wanted in *expected {
            expected_total += 1;
            if sources.contains(wanted) {
                expected_recalled += 1;
            } else {
                panic!("query {query:?} missed expected source {wanted}; got {sources:?}");
            }
        }
    }
    assert_eq!(expected_recalled, expected_total);
}
