//! What the built rules read: each frame the tops build, and each package,
//! typed once, and what every one of them needs of it gathered from that
//! typed body.

use astli_sema::typed::TypedBody;
use astli_sema::{Built, Elaboration};
use rustc_hash::FxHashSet;

use crate::operations::{self, Mixed, MixedKind, Select};
use crate::widths::{self, Decided, Width, WidthKind};

/// What the built rules read of one file, each finding once however many
/// bodies build it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Findings {
    /// The widths that differ.
    pub widths: Vec<Width>,
    /// The comparisons and shifts whose widths decide their result.
    pub decided: Vec<Decided>,
    /// The constant selects outside the range of what they select from.
    pub selects: Vec<Select>,
    /// The operands and values of differing signedness.
    pub mixed: Vec<Mixed>,
}

/// What the built rules read of each file, by its index, in what `built`
/// builds and in each package, which has one value whatever reaches it, so
/// what it declares is read whether or not a top uses it.
pub(crate) fn read(elaboration: &Elaboration, built: &Built) -> Vec<Findings> {
    let counters = operations::counters(elaboration);
    let walk = |built: &Built| {
        TypedBody::each(elaboration, built, |body, walked| {
            let frame = &built.frames()[body.frame()];
            let mut widths = widths::Walk::new(elaboration, frame, walked);
            let mut operations = operations::Walk::new(elaboration, frame, walked, &counters);
            body.conversions(|conversion| {
                operations.conversion(&body, &conversion);
                widths.conversion(&body, &conversion);
            });
            operations.operations(&body);
            let (widths, decided) = widths.finish();
            let (selects, mixed) = operations.finish();
            let found = Findings {
                widths,
                decided,
                selects,
                mixed,
            };
            (frame.file, found)
        })
    };
    let walked = [walk(built), walk(&Built::packages(elaboration))];

    let files = elaboration.design().files().count();
    let mut found = vec![Findings::default(); files];
    let mut seen = FxHashSet::default();
    for (file, frame) in walked.into_iter().flatten() {
        let into = &mut found[file.index()];
        let mut first = |at, kind: u8| seen.insert((file, at, kind));
        (into.widths).extend(frame.widths.into_iter().filter(|it| {
            let kind = match it.kind {
                WidthKind::Assign => 0,
                WidthKind::Connection { .. } => 1,
                WidthKind::Compare => 2,
                WidthKind::Override { .. } => 3,
                WidthKind::Argument { .. } => 4,
                WidthKind::Return { .. } => 5,
            };
            first(it.source, kind)
        }));
        (into.decided).extend(
            (frame.decided.into_iter()).filter(|it| first(it.at, 6 + u8::from(it.kind.is_shift()))),
        );
        (into.selects).extend(frame.selects.into_iter().filter(|it| first(it.at, 8)));
        (into.mixed).extend(frame.mixed.into_iter().filter(|it| {
            let given = matches!(it.kind, MixedKind::Given { .. });
            first(it.at, 9 + u8::from(given))
        }));
    }
    found
}
