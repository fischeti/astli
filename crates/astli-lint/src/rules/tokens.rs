//! Keywords and names that are a finding wherever they stand, even in code
//! the parser kept as written.

use astli_syntax::SyntaxKind::{DEFPARAM_KW, MACRO_ARG, REG_KW, SYSTEM_IDENT};

use crate::rule::Cx;

/// `defparam` changes a parameter from anywhere in the hierarchy, so an
/// instance's parameters are no longer where it is instantiated. The
/// standard deprecates it.
pub(crate) fn forbid_defparam(cx: &mut Cx) {
    for keyword in cx.tokens(DEFPARAM_KW) {
        let diagnostic = cx
            .diagnostic(keyword.text_range(), "`defparam`")
            .pointing("override the parameter where the module is instantiated, `#(.Name(value))`");
        cx.report(diagnostic);
    }
}

/// The system tasks and functions the standard names, sorted: those of
/// Clauses 20 and 21, the assertion and coverage control tasks, the sampled
/// value, array query and randomization functions of Clauses 16, 18 and 7,
/// the timing checks of Clause 31, `$sdf_annotate`, `$root` and `$unit`, and
/// what Annex D lists as common additions. The VCD file's own keywords, as
/// `$var`, are not tasks and are left out.
const STANDARD: &[&str] = &[
    "$acos",
    "$acosh",
    "$asin",
    "$asinh",
    "$assertcontrol",
    "$assertfailoff",
    "$assertfailon",
    "$assertkill",
    "$assertnonvacuouson",
    "$assertoff",
    "$asserton",
    "$assertpassoff",
    "$assertpasson",
    "$assertvacuousoff",
    "$async$and$array",
    "$async$and$plane",
    "$async$nand$array",
    "$async$nand$plane",
    "$async$nor$array",
    "$async$nor$plane",
    "$async$or$array",
    "$async$or$plane",
    "$atan",
    "$atan2",
    "$atanh",
    "$bits",
    "$bitstoreal",
    "$bitstoshortreal",
    "$cast",
    "$ceil",
    "$changed",
    "$changed_gclk",
    "$changing_gclk",
    "$clog2",
    "$cos",
    "$cosh",
    "$countbits",
    "$countdrivers",
    "$countones",
    "$coverage_control",
    "$coverage_get",
    "$coverage_get_max",
    "$coverage_merge",
    "$coverage_save",
    "$dimensions",
    "$display",
    "$displayb",
    "$displayh",
    "$displayo",
    "$dist_chi_square",
    "$dist_erlang",
    "$dist_exponential",
    "$dist_normal",
    "$dist_poisson",
    "$dist_t",
    "$dist_uniform",
    "$dumpall",
    "$dumpfile",
    "$dumpflush",
    "$dumplimit",
    "$dumpoff",
    "$dumpon",
    "$dumpports",
    "$dumpportsall",
    "$dumpportsflush",
    "$dumpportslimit",
    "$dumpportsoff",
    "$dumpportson",
    "$dumpvars",
    "$error",
    "$exit",
    "$exp",
    "$falling_gclk",
    "$fatal",
    "$fclose",
    "$fdisplay",
    "$fdisplayb",
    "$fdisplayh",
    "$fdisplayo",
    "$fell",
    "$fell_gclk",
    "$feof",
    "$ferror",
    "$fflush",
    "$fgetc",
    "$fgets",
    "$finish",
    "$floor",
    "$fmonitor",
    "$fmonitorb",
    "$fmonitorh",
    "$fmonitoro",
    "$fopen",
    "$fread",
    "$fscanf",
    "$fseek",
    "$fstrobe",
    "$fstrobeb",
    "$fstrobeh",
    "$fstrobeo",
    "$ftell",
    "$fullskew",
    "$future_gclk",
    "$fwrite",
    "$fwriteb",
    "$fwriteh",
    "$fwriteo",
    "$get_coverage",
    "$getpattern",
    "$global_clock",
    "$high",
    "$hold",
    "$hypot",
    "$increment",
    "$incsave",
    "$inferred_clock",
    "$inferred_disable",
    "$info",
    "$input",
    "$isunbounded",
    "$isunknown",
    "$itor",
    "$key",
    "$left",
    "$list",
    "$ln",
    "$load_coverage_db",
    "$log",
    "$log10",
    "$low",
    "$monitor",
    "$monitorb",
    "$monitorh",
    "$monitoro",
    "$monitoroff",
    "$monitoron",
    "$nochange",
    "$nokey",
    "$nolog",
    "$onehot",
    "$onehot0",
    "$past",
    "$past_gclk",
    "$period",
    "$pow",
    "$printtimescale",
    "$q_add",
    "$q_exam",
    "$q_full",
    "$q_initialize",
    "$q_remove",
    "$q_type",
    "$random",
    "$readmemb",
    "$readmemh",
    "$realtime",
    "$realtobits",
    "$recovery",
    "$recrem",
    "$removal",
    "$reset",
    "$reset_count",
    "$reset_value",
    "$restart",
    "$rewind",
    "$right",
    "$rising_gclk",
    "$root",
    "$rose",
    "$rose_gclk",
    "$rtoi",
    "$sampled",
    "$save",
    "$scale",
    "$scope",
    "$sdf_annotate",
    "$set_coverage_db_name",
    "$setup",
    "$setuphold",
    "$sformat",
    "$sformatf",
    "$shortrealtobits",
    "$showscopes",
    "$showvars",
    "$signed",
    "$sin",
    "$sinh",
    "$size",
    "$skew",
    "$sqrt",
    "$sreadmemb",
    "$sreadmemh",
    "$sscanf",
    "$stable",
    "$stable_gclk",
    "$stacktrace",
    "$steady_gclk",
    "$stime",
    "$stop",
    "$strobe",
    "$strobeb",
    "$strobeh",
    "$strobeo",
    "$swrite",
    "$swriteb",
    "$swriteh",
    "$swriteo",
    "$sync$and$array",
    "$sync$and$plane",
    "$sync$nand$array",
    "$sync$nand$plane",
    "$sync$nor$array",
    "$sync$nor$plane",
    "$sync$or$array",
    "$sync$or$plane",
    "$system",
    "$tan",
    "$tanh",
    "$test$plusargs",
    "$time",
    "$timeformat",
    "$timeprecision",
    "$timeskew",
    "$timeunit",
    "$typename",
    "$ungetc",
    "$unit",
    "$unpacked_dimensions",
    "$unsigned",
    "$urandom",
    "$urandom_range",
    "$value$plusargs",
    "$warning",
    "$width",
    "$write",
    "$writeb",
    "$writeh",
    "$writememb",
    "$writememh",
    "$writeo",
];

/// A name the standard has no system task or function for is a typo, or a
/// tool's or a PLI library's own, which the standard lets a tool add. The
/// first is found only when a simulator runs, often in a regression rather
/// than on the author's machine, so it is reported, and a project lists the
/// others in `allow`.
///
/// What `invalid-system-task-function` reports is left to that rule.
pub(crate) fn unknown_system_name(cx: &mut Cx) {
    let allow = cx.options.patterns("allow");
    for name in cx.tokens(SYSTEM_IDENT) {
        let text = name.text();
        if STANDARD.binary_search(&text).is_ok()
            || matches!(text, "$psprintf" | "$srandom")
            || allow.iter().any(|it| it.matches(text))
        {
            continue;
        }
        let mut diagnostic = cx.diagnostic(
            name.text_range(),
            format!("unknown system task or function `{text}`"),
        );
        if let Some(near) = nearest(text) {
            diagnostic = diagnostic.pointing(format!("did you mean `{near}`?"));
        }
        cx.report(diagnostic);
    }
}

/// The name in [`STANDARD`] that `text` is at most two edits from, the first
/// of the nearest.
fn nearest(text: &str) -> Option<&'static str> {
    // A short name is two edits from many others, and none is the one meant.
    if text.len() < 5 {
        return None;
    }
    (STANDARD.iter())
        .map(|&known| (edits(text, known), known))
        .filter(|&(distance, _)| distance <= 2)
        .min_by_key(|&(distance, _)| distance)
        .map(|(_, known)| known)
}

/// The fewest single-character insertions, deletions and replacements that
/// turn `a` into `b`.
fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, &y) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (diagonal + usize::from(x != y))
                .min(above + 1)
                .min(row[j] + 1);
            diagonal = above;
        }
    }
    row[b.len()]
}

/// `$random` and `$dist_*` draw from one generator for the whole simulation,
/// so a change anywhere changes every value after it; `$urandom` and
/// randomization are stable per thread. `$psprintf` and `$srandom` are no
/// standard's, and `unknown-system-name` leaves them to this rule.
pub(crate) fn invalid_system_task_function(cx: &mut Cx) {
    for name in cx.tokens(SYSTEM_IDENT) {
        let instead = match name.text() {
            "$random" => "use `$urandom`",
            "$psprintf" => "use `$sformatf`",
            "$srandom" => "seed with `process::self().srandom()` or `obj.srandom()`",
            text if text.starts_with("$dist_") => "use `$urandom_range` or randomization",
            _ => continue,
        };
        let message = format!("`{}` is not to be used", name.text());
        cx.report(cx.diagnostic(name.text_range(), message).pointing(instead));
    }
}

/// `reg` is Verilog's variable, which says nothing of a register: an
/// `always` block's combinational output was one too. `logic` is the same
/// type and says no more than it means.
///
/// A macro's argument is left alone: the definition may paste it into a
/// name, as `` name``_t ``, and the tree does not say whether it does.
pub(crate) fn forbid_reg(cx: &mut Cx) {
    for keyword in cx.tokens(REG_KW) {
        if (keyword.parent_ancestors()).any(|node| node.kind() == MACRO_ARG) {
            continue;
        }
        let diagnostic = cx
            .diagnostic(keyword.text_range(), "`reg` instead of `logic`")
            .pointing("write `logic`")
            .fix(cx.span(keyword.text_range()), "logic");
        cx.report(diagnostic);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `unknown_system_name` looks a name up by bisection.
    #[test]
    fn the_standard_names_are_sorted() {
        assert!(STANDARD.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
