//! DanyWhere: where a deleted entry of a list belongs when "Undo" brings it
//! back (a word list, `word_lists/deleted.rs`; a word of one,
//! `word_lists/removed.rs`; a prompt, `prompt_library/taken_back.rs`),
//! whatever was added, moved or deleted meanwhile. Entries are told apart by
//! their ids, words by themselves.

/// Where `id` belongs among the ids `there`: after the one that came before
/// it in `order`, else before the one that came after it, as far as they are
/// there; else before all, since those there were made later.
pub fn place(there: &[&str], order: &[&str], id: &str) -> usize {
    let at = |other: &&str| there.iter().position(|one| one == other);
    let mut sides = order.split(|other| *other == id);
    let before = sides.next().unwrap_or_default();
    let after = sides.next().unwrap_or_default();
    let behind = before.iter().rev().find_map(at).map(|index| index + 1);
    behind
        .or_else(|| after.iter().find_map(at))
        .unwrap_or_default()
}

/// `now`, with those entries of `earlier` that are gone at their places
/// among them: the order to remember when another entry is deleted while
/// earlier ones may still come back.
pub fn with_earlier<T: Clone>(mut now: Vec<T>, earlier: &[T], id: impl Fn(&T) -> &str) -> Vec<T> {
    let order: Vec<&str> = earlier.iter().map(&id).collect();
    for entry in earlier {
        let there: Vec<&str> = now.iter().map(&id).collect();
        if !there.contains(&id(entry)) {
            let at = place(&there, &order, id(entry));
            now.insert(at, entry.clone());
        }
    }
    now
}

/// `now` with the entries `order` knows in its order, at the places they have
/// among the others: an entry the defaults got for a while stood before a
/// profile's own ones.
pub fn in_order<T: Clone>(now: Vec<T>, order: &[String], id: impl Fn(&T) -> &str) -> Vec<T> {
    let rank = |entry: &T| order.iter().position(|other| other == id(entry));
    let mut sorted: Vec<T> = now.iter().filter(|e| rank(e).is_some()).cloned().collect();
    sorted.sort_by_key(rank);
    let mut sorted = sorted.into_iter();
    let mut next = |entry: T| match rank(&entry) {
        Some(_) => sorted.next().unwrap_or(entry),
        None => entry,
    };
    now.into_iter().map(&mut next).collect()
}
