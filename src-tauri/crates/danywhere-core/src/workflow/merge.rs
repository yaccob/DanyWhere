//! Equal circles as one: two circles in which every event does the same
//! and leads to equal circles are the same circle. The way the drawings of
//! the user's keys merged them (partition refinement, as `minimize` of the
//! drawing scripts), then numbered from rest.

use std::collections::{BTreeMap, HashMap, VecDeque};

use super::keys::normalized;
use super::model::{Exit, Workflow, REST};
use super::model::{On, OTHER_KEY};

/// The key an exit's event names, in one spelling.
fn event_key(exit: &Exit) -> String {
    match (&exit.on, exit.keys.as_deref()) {
        (On::Press, Some(OTHER_KEY)) => OTHER_KEY.to_string(),
        (On::Press | On::Release | On::Time, Some(keys)) => normalized(keys),
        (_, keys) => keys.unwrap_or_default().trim().to_string(),
    }
}

/// What an exit does apart from where it leads, as one text.
fn behaviour(exit: &Exit) -> String {
    serde_json::json!([
        exit.on.name(),
        event_key(exit),
        exit.ms,
        exit.steps,
        exit.pieces,
        exit.extra,
    ])
    .to_string()
}

/// The order of exits within a circle: by event and key.
fn order(exit: &Exit) -> (String, String, Option<u64>) {
    (exit.on.name().to_string(), event_key(exit), exit.ms)
}

impl Workflow {
    /// The workflow with equal circles merged and the circles numbered
    /// anew, in the order the exits reach them from rest (each circle's
    /// exits by event and key); exits of circles no way reaches are left
    /// out, and
    /// the exits are named `x1`, `x2`, … in that order. Two workflows that
    /// do the same come out alike.
    pub fn merged(&self) -> Workflow {
        self.merged_naming().0
    }

    /// [`Workflow::merged`], with the id each exit has now by the id it had
    /// before: of equal exits only one is kept, and it stands for the
    /// others.
    pub(crate) fn merged_naming(&self) -> (Workflow, HashMap<String, String>) {
        let numbers = self.circle_numbers();
        let mut block: HashMap<u32, usize> = numbers.iter().map(|&nr| (nr, 0)).collect();
        let mut count = 1;
        loop {
            let mut ids: HashMap<String, usize> = HashMap::new();
            let mut next = HashMap::new();
            for &nr in &numbers {
                let mut signature: Vec<String> = self
                    .exits_from(nr)
                    .map(|exit| {
                        let target = block
                            .get(&exit.to)
                            .map_or_else(|| format!("?{}", exit.to), usize::to_string);
                        format!("{}>{target}", behaviour(exit))
                    })
                    .collect();
                signature.sort();
                let key = format!("{}|{}", block[&nr], signature.join("\n"));
                let fresh = ids.len();
                next.insert(nr, *ids.entry(key).or_insert(fresh));
            }
            let settled = ids.len() == count;
            count = ids.len();
            block = next;
            if settled {
                break;
            }
        }
        // Each block by its first circle; rest is first of all.
        let mut first: HashMap<usize, u32> = HashMap::new();
        for &nr in &numbers {
            first.entry(block[&nr]).or_insert(nr);
        }
        let stands_for = |nr: u32| block.get(&nr).map_or(nr, |b| first[b]);
        let mut exits_of: BTreeMap<u32, Vec<&Exit>> = BTreeMap::new();
        for exit in &self.exits {
            if stands_for(exit.from) == exit.from {
                exits_of.entry(exit.from).or_default().push(exit);
            }
        }
        for exits in exits_of.values_mut() {
            exits.sort_by_key(|exit| order(exit));
        }
        let mut new_nr: HashMap<u32, u32> = HashMap::from([(REST, REST)]);
        let mut queue = VecDeque::from([REST]);
        let mut reached = vec![REST];
        while let Some(nr) = queue.pop_front() {
            for exit in exits_of.get(&nr).into_iter().flatten() {
                let to = stands_for(exit.to);
                if let std::collections::hash_map::Entry::Vacant(entry) = new_nr.entry(to) {
                    entry.insert(reached.len() as u32);
                    reached.push(to);
                    queue.push_back(to);
                }
            }
        }
        let mut exits = Vec::new();
        let mut naming = HashMap::new();
        for &nr in &reached {
            for exit in exits_of.get(&nr).into_iter().flatten() {
                let to = stands_for(exit.to);
                naming.insert(format!("x{}", exits.len() + 1), exit.id.clone());
                exits.push(Exit {
                    id: format!("x{}", exits.len() + 1),
                    from: new_nr[&nr],
                    to: new_nr.get(&to).copied().unwrap_or(to),
                    ..(*exit).clone()
                });
            }
        }
        (
            Workflow {
                exits,
                ..self.clone()
            },
            naming,
        )
    }
}
