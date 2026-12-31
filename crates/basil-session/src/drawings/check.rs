//! What someone should look at before the drawings go out.

use super::pdf::can_write;
use super::steps::{Part, Step, is_temporary};
use super::{Drawings, Split};
use crate::{Kind, describe};
use basil_core::schedule::DAY;
use basil_core::{Entity, Vec3, props};

/// `"Wall"`, `"Wall and Door"`, `"Wall, Door and 3 more"`.
fn some(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [a] => format!("“{a}”"),
        [a, b] => format!("“{a}” and “{b}”"),
        [a, b, rest @ ..] => format!("“{a}”, “{b}” and {} more", rest.len()),
    }
}

/// `"is"` for one, `"are"` for more.
fn verb<'a>(n: usize, one: &'a str, more: &'a str) -> &'a str {
    if n == 1 { one } else { more }
}

pub(super) fn checks(set: &Drawings) -> Vec<String> {
    let mut found = Vec::new();
    let real = |e: &&Entity| Kind::of(e) != Kind::Space;
    let entities: Vec<&Entity> = set.scene.entities().iter().filter(real).collect();
    if set.steps.is_empty() {
        found.push(
            "Nothing here has a date to go in or come out, so there are no phases to draw. Give \
             elements dates, or select a group and use Sequence."
                .into(),
        );
        return found;
    }
    let phases = set.options.split == Split::Phases;
    let one_day = |s: &Step| s.from == set.steps[0].from && s.to == s.from;
    let together = set.steps.len() > 1 && set.steps.iter().all(one_day);
    if together {
        found.push(
            "Every phase is on the same day. Select the group that holds them and use Sequence \
             to put them one after another."
                .into(),
        );
    }

    // New work where something still stands.
    let leaving = entities
        .iter()
        .filter(|e| e.lifespan.end.is_some() && !is_temporary(e));
    let leaving: Vec<&&Entity> = leaving.collect();
    let clash = |new: &&&Entity| {
        let start = new.lifespan.start;
        !is_temporary(new)
            && leaving.iter().any(|old| {
                old.id != new.id
                    && start.is_some_and(|s| {
                        old.lifespan.end.is_some_and(|t| s < t)
                            && old.lifespan.start.is_none_or(|before| before <= s)
                    })
                    && overlap(new, old)
            })
    };
    let clashing: Vec<&str> = entities
        .iter()
        .filter(clash)
        .map(|e| e.name.as_str())
        .collect();
    if !clashing.is_empty() {
        found.push(format!(
            "{} {} in before what stands there comes out.",
            some(&clashing),
            verb(clashing.len(), "goes", "go"),
        ));
    }

    let staying: Vec<&str> = entities
        .iter()
        .filter(|e| is_temporary(e) && e.lifespan.end.is_none())
        .map(|e| e.name.as_str())
        .collect();
    if !staying.is_empty() {
        found.push(format!(
            "{} {} temporary, with no date to come out.",
            some(&staying),
            verb(staying.len(), "is", "are"),
        ));
    }

    if phases && !together {
        // Days the later of two phases has started and the earlier hasn't finished.
        let mut pairs = Vec::new();
        for (i, a) in set.steps.iter().enumerate() {
            for b in &set.steps[i + 1..] {
                let both = a.to.0.min(b.to.0).saturating_sub(b.from.0);
                let days = both.div_euclid(DAY) + 1;
                if days > 1 {
                    pairs.push((days, &a.name, &b.name));
                }
            }
        }
        pairs.sort_by_key(|(days, ..)| std::cmp::Reverse(*days));
        if let Some((days, a, b)) = pairs.first() {
            let more = match pairs.len() - 1 {
                0 => String::new(),
                1 => ", and 1 more pair of phases does too".into(),
                n => format!(", and {n} more pairs of phases do too"),
            };
            found.push(format!(
                "“{a}” and “{b}” overlap by {days} days{more}. Their sheets show each other’s work \
                 as also under way. Draw by month to see it in order."
            ));
        }
        let loose = set
            .steps
            .iter()
            .filter(|s| s.group.is_none() && set.steps.len() > 1);
        for step in loose {
            let n = entities.iter().filter(|e| step.changes(e)).count();
            found.push(format!(
                "{n} {} in no phase. {} on a sheet of {} own.",
                verb(n, "element is", "elements are"),
                verb(n, "It is", "They are"),
                verb(n, "its", "their"),
            ));
        }
        if set.steps.len() == 1 && set.steps[0].group.is_none() {
            found.push(
                "All the work is on one sheet, because it isn’t in groups. Use Group by to make \
                 phases of it."
                    .into(),
            );
        }
    }

    let hidden = entities.iter().filter(|e| set.hidden.contains(&e.id));
    let hidden = hidden.count();
    if hidden > 0 {
        found.push(format!(
            "{hidden} hidden {} drawn, but {} counted.",
            verb(hidden, "element isn’t", "elements aren’t"),
            verb(hidden, "is", "are"),
        ));
    }

    // A cost that leaves work out reads as the whole cost.
    let bought = |e: &&&Entity| set.steps.iter().any(|s| s.goes_in(e));
    let (priced, free): (Vec<&Entity>, Vec<&Entity>) = entities
        .iter()
        .filter(bought)
        .partition(|e| describe::cost(e).is_some());
    if !priced.is_empty() && !free.is_empty() {
        let names: Vec<&str> = free.iter().map(|e| e.name.as_str()).collect();
        found.push(format!(
            "{} {} no price, so the costs leave {} out.",
            some(&names),
            verb(free.len(), "has", "have"),
            verb(free.len(), "it", "them"),
        ));
    }

    let info = set.info();
    if info.name.trim().is_empty() {
        found.push("The project has no name for the title block.".into());
    }
    let noted = entities.iter().filter_map(|e| e.text(props::NOTE));
    let written = [&info.name, &info.address, &info.client, &info.architect]
        .into_iter()
        .chain(set.steps.iter().flat_map(|s| [&s.name, &s.note]))
        .map(String::as_str)
        .chain(noted)
        .find(|text| !can_write(text));
    if let Some(text) = written {
        let letters: String = text
            .chars()
            .filter(|c| !can_write(&c.to_string()))
            .collect();
        let few: String = letters.chars().take(6).collect();
        found.push(format!(
            "The PDF can’t show these letters: {few}. An SVG can."
        ));
    }
    found
}

/// Whether two elements take up the same space, by the boxes around them. Touching isn't enough.
fn overlap(a: &Entity, b: &Entity) -> bool {
    const TOUCHING: f64 = 0.02;
    let (one, two) = (a.world_bounds(), b.world_bounds());
    let gap = Vec3::splat(TOUCHING);
    if one.max.cmple(two.min + gap).any() || two.max.cmple(one.min + gap).any() {
        return false;
    }
    // Turned boxes can be apart when the upright ones around them aren't.
    let (p, q) = (a.world_corners(), b.world_corners());
    let sides = [a, b].map(|e| [e.rotation * Vec3::X, e.rotation * Vec3::Y]);
    sides.as_flattened().iter().all(|axis| {
        let span = |corners: &[Vec3; 8]| {
            corners
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |r, c| {
                    let d = (*c - a.origin).dot(*axis);
                    (r.0.min(d), r.1.max(d))
                })
        };
        let ((a0, a1), (b0, b1)) = (span(&p), span(&q));
        a1 > b0 + TOUCHING && b1 > a0 + TOUCHING
    })
}

/// A step's parts on its sheet, most telling first.
pub(super) const PARTS: [Part; 6] = [
    Part::New,
    Part::Removed,
    Part::Temporary,
    Part::TakenDown,
    Part::Other,
    Part::Existing,
];
