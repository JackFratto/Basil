//! How much goes in and comes out in each phase, and what it costs.

use super::Drawings;
use super::steps::Part;
use crate::{Kind, describe};
use basil_core::{Entity, PropertyValue, props};
use std::collections::BTreeMap;

/// Elements of one kind and material that a phase puts in or takes out.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub part: Part,
    pub kind: Kind,
    pub material: String,
    pub count: usize,
    /// How much of it, if all of them are measured in the same unit.
    pub quantity: Option<(f64, String)>,
    /// What it costs to put in, and the currency, if they share one.
    pub cost: Option<(f64, String)>,
}

/// A sum in one unit. `None` once something has no amount, or another unit.
type Sum = Option<(f64, String)>;

fn add(sum: Sum, next: Option<(f64, &str)>) -> Sum {
    let ((total, unit), (amount, other)) = sum.zip(next)?;
    (unit == other).then_some((total + amount, unit))
}

fn quantity(e: &Entity) -> Option<(f64, &str)> {
    match e.properties.get(props::QUANTITY)? {
        PropertyValue::Number { value, unit } => Some((*value, unit.as_deref().unwrap_or(""))),
        _ => None,
    }
}

impl Drawings {
    /// What step `index` puts in and takes out: new work first, then what comes out, then what is
    /// put up for the work.
    pub fn quantities(&self, index: usize) -> Vec<Row> {
        let Some(step) = self.steps.get(index) else {
            return Vec::new();
        };
        let order = |part| match part {
            Part::New => 0,
            Part::Removed => 1,
            Part::Temporary => 2,
            _ => 3,
        };
        let place = |kind| Kind::ALL.iter().position(|k| *k == kind);
        let mut rows: BTreeMap<_, Row> = BTreeMap::new();
        for e in self.scene.entities() {
            let kind = Kind::of(e);
            let Some(part) = step.part(e).filter(|_| step.changes(e)) else {
                continue;
            };
            let material = e.text(props::MATERIAL).unwrap_or_default().trim();
            // Its cost is what it took to put in, not what it takes to remove.
            let cost = describe::cost(e).filter(|_| !part.comes_out());
            rows.entry((order(part), place(kind), material.to_string()))
                .and_modify(|row| {
                    row.count += 1;
                    row.quantity = add(row.quantity.take(), quantity(e));
                    row.cost = add(row.cost.take(), cost);
                })
                .or_insert_with(|| Row {
                    part,
                    kind,
                    material: material.into(),
                    count: 1,
                    quantity: quantity(e).map(|(n, unit)| (n, unit.into())),
                    cost: cost.map(|(n, currency)| (n, currency.into())),
                });
        }
        rows.into_values().collect()
    }

    /// What the work of step `index` costs, if everything with a price is in one currency.
    pub fn cost(&self, index: usize) -> Option<(f64, String)> {
        let step = self.steps.get(index)?;
        let entities = self.scene.entities().iter();
        let own = entities.filter(|e| step.goes_in(e));
        let mut costs = own.filter_map(describe::cost);
        let (first, currency) = costs.next()?;
        costs.try_fold((first, currency.into()), |sum, c| add(Some(sum), Some(c)))
    }
}

/// A value in a row, safe to open in a spreadsheet: names come from other people's files, and one
/// that starts like a formula would run as one. Excel starts a new value at a semicolon where a
/// comma is the decimal sign, whatever the quotes say, so there are none.
fn cell(text: &str) -> String {
    let text = text.replace(char::is_control, " ").replace(';', ",");
    let formula = text.trim_start().starts_with(['=', '+', '-', '@']);
    let text = if formula { format!("'{text}") } else { text };
    if text.contains([',', '"', '\'']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

pub(super) fn csv(set: &Drawings) -> String {
    // The mark at the start tells Excel that the letters are Unicode.
    let mut out = String::from(
        "\u{feff}Sheet,Phase,Starts,Finishes,Change,Type,Material,Count,Quantity,Unit,Cost,Currency\r\n",
    );
    for (index, sheet) in set.sheets.iter().enumerate() {
        let Some(i) = sheet.step() else { continue };
        let step = &set.steps[i];
        for row in set.work_on(index) {
            let (quantity, unit) = row.quantity.map_or_else(Default::default, |(n, unit)| {
                // Without the last digits that adding up leaves.
                (((n * 1000.0).round() / 1000.0).to_string(), unit)
            });
            let (cost, currency) = row.cost.map_or_else(Default::default, |(n, currency)| {
                (format!("{n:.2}"), currency)
            });
            let cells = [
                sheet.number.clone(),
                cell(&step.name),
                describe::date(step.from),
                describe::date(step.to),
                row.part.label().into(),
                row.kind.label().into(),
                cell(&row.material),
                row.count.to_string(),
                quantity,
                cell(&unit),
                cost,
                cell(&currency),
            ];
            out.push_str(&cells.join(","));
            out.push_str("\r\n");
        }
    }
    out
}
