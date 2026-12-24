//! The pattern matcher on its own: syntax, matching, captures, and the limits.

mod stack;

use fabric_engine::budget::{Budget, Trap};
use fabric_engine::chars::Chars;
use fabric_engine::regexp::{self, Error, Flags};

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn compile(pat: &str, flags: &str) -> Result<regexp::Program, Error> {
    regexp::compile(&units(pat), Flags::parse(&units(flags)).expect("valid flags"))
}

/// The whole match and each group as text (`None` for a group that did not take part), from
/// the first match at or after `from`.
fn exec_from(pat: &str, flags: &str, input: &str, from: usize) -> Option<Vec<Option<String>>> {
    let prog = compile(pat, flags).unwrap_or_else(|e| panic!("/{pat}/{flags} does not compile: {e:?}"));
    let chars = Chars::from_text(input);
    let caps = regexp::exec_unlimited(&prog, &chars, from)?;
    let all: Vec<u16> = input.encode_utf16().collect();
    Some(
        caps.chunks(2)
            .map(|c| {
                if c[0] == regexp::UNSET || c[1] == regexp::UNSET {
                    None
                } else {
                    Some(String::from_utf16_lossy(&all[c[0] as usize..c[1] as usize]))
                }
            })
            .collect(),
    )
}

fn exec(pat: &str, flags: &str, input: &str) -> Option<Vec<Option<String>>> {
    exec_from(pat, flags, input, 0)
}

fn m(pat: &str, flags: &str, input: &str) -> String {
    match exec(pat, flags, input) {
        None => "null".to_string(),
        Some(v) => v
            .iter()
            .map(|s| s.as_deref().map_or("undefined".to_string(), |s| format!("{s:?}")))
            .collect::<Vec<_>>()
            .join(","),
    }
}

fn syntax_error(pat: &str, flags: &str) -> bool {
    matches!(compile(pat, flags), Err(Error::Syntax(_)))
}

#[test]
fn literals_classes_and_alternation() {
    assert_eq!(m("abc", "", "xxabcxx"), "\"abc\"");
    assert_eq!(m("a|ab", "", "abc"), "\"a\"");
    assert_eq!(m("[a-c]+", "", "xxbcaz"), "\"bca\"");
    assert_eq!(m("[^a-c]+", "", "abxyc"), "\"xy\"");
    assert_eq!(m("\\d+", "", "ab 123 c"), "\"123\"");
    assert_eq!(m("\\s\\S", "", "a b"), "\" b\"");
    assert_eq!(m("^$", "", ""), "\"\"");
    assert_eq!(m("a.c", "", "a\nc"), "null");
    assert_eq!(m("a.c", "s", "a\nc"), "\"a\\nc\"");
}

#[test]
fn quantifiers_are_greedy_or_lazy() {
    assert_eq!(m("a+", "", "aaa"), "\"aaa\"");
    assert_eq!(m("a+?", "", "aaa"), "\"a\"");
    assert_eq!(m("a{2,3}", "", "aaaa"), "\"aaa\"");
    assert_eq!(m("a{2,3}?", "", "aaaa"), "\"aa\"");
    assert_eq!(m("a{2}", "", "a"), "null");
    assert_eq!(m("a{2,}", "", "aaaaa"), "\"aaaaa\"");
    assert_eq!(m("(a|ab)(c|bcd)(d*)", "", "abcd"), "\"abcd\",\"a\",\"bcd\",\"\"");
    assert_eq!(m("a{0}b", "", "ab"), "\"b\"");
    assert_eq!(m("x*", "", "yyy"), "\"\"");
}

#[test]
fn captures_backreferences_and_names() {
    assert_eq!(m("(a)(b)?", "", "ac"), "\"a\",\"a\",undefined");
    assert_eq!(m("(a)\\1", "", "aa"), "\"aa\",\"a\"");
    assert_eq!(m("(?<x>a)\\k<x>", "", "aa"), "\"aa\",\"a\"");
    assert_eq!(m("\\1(a)", "", "a"), "\"a\",\"a\"", "a forward reference matches empty");
    assert_eq!(m("(?:a)(b)", "", "ab"), "\"ab\",\"b\"");
    let prog = compile("(?<year>\\d{4})-(?<month>\\d{2})", "").expect("compiles");
    assert_eq!(prog.names, vec![("year".to_string(), 1), ("month".to_string(), 2)]);
    assert_eq!(prog.ncap, 2);
}

#[test]
fn an_empty_iteration_clears_what_it_matched() {
    assert_eq!(m("(a*)*", "", "b"), "\"\",undefined");
    assert_eq!(m("(a*)?", "", "b"), "\"\",undefined");
    assert_eq!(
        m("(z)((a+)?(b+)?(c))*", "", "zaacbbbcac"),
        "\"zaacbbbcac\",\"z\",\"ac\",\"a\",undefined,\"c\""
    );
    assert_eq!(m("(a|b)*", "", "ab"), "\"ab\",\"b\"");
}

#[test]
fn lookaround() {
    assert_eq!(m("(?=(a+))a*b\\1", "", "baaabac"), "\"aba\",\"a\"");
    assert_eq!(
        m("(.*?)a(?!(a+)b\\2c)\\2(.*)", "", "baaabaac"),
        "\"baaabaac\",\"ba\",undefined,\"abaac\""
    );
    assert_eq!(m("(?<=\\$)\\d+(\\.\\d*)?", "", "cost $10.50"), "\"10.50\",\".50\"");
    assert_eq!(m("(?<!a)b", "", "abcb"), "\"b\"");
    assert_eq!(exec_from("(?<!a)b", "", "abcb", 0).map(|v| v.len()), Some(1));
    assert_eq!(
        m("(?<=(\\d+)(\\d+))$", "", "1053"),
        "\"\",\"1\",\"053\"",
        "a lookbehind captures backwards"
    );
    assert_eq!(m("(?<=\\1(a))b", "", "aab"), "\"b\",\"a\"");
    assert_eq!(m("(?!a)\\w", "", "ab"), "\"b\"");
}

#[test]
fn case_insensitive_matching() {
    assert_eq!(m("abc", "i", "xABCx"), "\"ABC\"");
    assert_eq!(m("[a-z]+", "i", "HeLLo"), "\"HeLLo\"");
    assert_eq!(m("[^a-z]", "i", "AB1"), "\"1\"");
    assert_eq!(
        m("k", "i", "\u{212A}"),
        "null",
        "the Kelvin sign is not k without the u flag"
    );
    assert_eq!(m("k", "iu", "\u{212A}"), "\"\u{212A}\"");
    assert_eq!(m("\\w", "iu", "\u{17F}"), "\"\u{17F}\"");
    assert_eq!(m("\\w", "i", "\u{17F}"), "null");
    assert_eq!(m("(a)\\1", "i", "aA"), "\"aA\",\"a\"");
    assert_eq!(m("σ", "iu", "ς"), "\"ς\"");
}

#[test]
fn unicode_mode_reads_code_points() {
    assert_eq!(m("^.$", "u", "\u{1F600}"), "\"\u{1F600}\"");
    assert_eq!(m("^.$", "", "\u{1F600}"), "null");
    assert_eq!(m("\\u{1F600}", "u", "x\u{1F600}"), "\"\u{1F600}\"");
    assert_eq!(m("[\u{1F600}-\u{1F64F}]", "u", "a\u{1F601}"), "\"\u{1F601}\"");
    assert_eq!(m("\\ud83d\\ude00", "u", "\u{1F600}"), "\"\u{1F600}\"");
    assert_eq!(m("^[^x]$", "u", "\u{1F600}"), "\"\u{1F600}\"");
    assert_eq!(m("^\\S$", "u", "\u{1F600}"), "\"\u{1F600}\"");
    assert_eq!(m("\\p{ASCII}+", "u", "abc\u{e9}"), "\"abc\"");
    assert_eq!(m("\\P{ASCII}", "u", "abc\u{e9}"), "\"\u{e9}\"");
    assert_eq!(m("\\p{Lowercase}", "u", "ABc"), "\"c\"");
    assert_eq!(m("(?<=\u{1F600})a", "u", "\u{1F600}a"), "\"a\"");
}

#[test]
fn anchors_and_word_boundaries() {
    assert_eq!(m("^b", "", "a\nb"), "null");
    assert_eq!(m("^b", "m", "a\nb"), "\"b\"");
    assert_eq!(m("a$", "m", "a\nb"), "\"a\"");
    assert_eq!(m("\\bfoo\\b", "", "a foo b"), "\"foo\"");
    assert_eq!(m("\\Boo", "", "foo"), "\"oo\"");
    assert_eq!(m("\\b", "", ""), "null");
}

#[test]
fn sticky_matches_only_at_the_start_position() {
    assert_eq!(exec_from("b", "y", "abc", 0), None);
    assert_eq!(
        exec_from("b", "y", "abc", 1).map(|v| v[0].clone()),
        Some(Some("b".to_string()))
    );
    assert_eq!(exec_from("b", "", "abc", 2), None);
}

#[test]
fn annex_b_syntax_without_the_u_flag() {
    assert_eq!(m("\\8", "", "8"), "\"8\"");
    assert_eq!(m("a{", "", "a{"), "\"a{\"");
    assert_eq!(m("a{1", "", "a{1"), "\"a{1\"");
    assert_eq!(m("a{,5}", "", "a{,5}"), "\"a{,5}\"");
    assert_eq!(m("[\\d-x]+", "", "1-x"), "\"1-x\"");
    assert_eq!(m("\\0", "", "\0"), "\"\\0\"");
    assert_eq!(m("\\101", "", "A"), "\"A\"");
    assert_eq!(m("\\x4", "", "x4"), "\"x4\"");
    assert_eq!(m("\\u12", "", "u12"), "\"u12\"");
    assert_eq!(m("\\c", "", "\\c"), "\"\\\\c\"");
    assert_eq!(m("\\ca", "", "\u{1}"), "\"\\u{1}\"");
    assert_eq!(m("]", "", "]"), "\"]\"");
    assert_eq!(m("}", "", "}"), "\"}\"");
    assert_eq!(m("\\k", "", "k"), "\"k\"");
    assert_eq!(m("(?=a)*b", "", "b"), "\"b\"", "a lookahead can be quantified");
    assert_eq!(
        m("\\2(a)", "", "\u{2}a"),
        "\"\\u{2}a\",\"a\"",
        "\\2 with one group is an octal escape"
    );
}

#[test]
fn syntax_errors() {
    for (p, f) in [
        ("(", ""),
        (")", ""),
        ("*", ""),
        ("a**", ""),
        ("+a", ""),
        ("[b-a]", ""),
        ("\\k<x>(?<y>a)", ""),
        ("(?<n>a)(?<n>b)", ""),
        ("{1}", ""),
        ("a{2,1}", ""),
        ("[", ""),
        ("(?<=a)*", ""),
        ("^*", ""),
        ("\\", ""),
        ("(?", ""),
        ("(?<1a>x)", ""),
        ("{", "u"),
        ("}", "u"),
        ("]", "u"),
        ("\\u{110000}", "u"),
        ("\\u12", "u"),
        ("\\x4", "u"),
        ("\\-", "u"),
        ("\\c", "u"),
        ("a{", "u"),
        ("[\\d-x]", "u"),
        ("\\1", "u"),
        ("(?=a)*", "u"),
        ("\\00", "u"),
        ("\\p{", "u"),
    ] {
        assert!(syntax_error(p, f), "/{p}/{f} should be a syntax error");
    }
}

#[test]
fn unsupported_is_reported_not_guessed() {
    // Property escapes are built from pinned Unicode tables; only the `v` flag's string
    // properties and set operations are still unsupported.
    assert!(compile("\\p{Script=Greek}", "u").is_ok());
    assert!(compile("\\p{Lu}", "u").is_ok());
    assert!(compile("[a--b]", "v").is_ok());
}

#[test]
fn an_unknown_property_is_a_syntax_error_not_unsupported() {
    for p in [
        "\\p{Nope}",
        "\\p{Script=Nope}",
        "\\p{lu}",
        "\\p{Line_Break=Alphabetic}",
        "\\p{Script}",
        "\\p{ASCII=Yes}",
    ] {
        assert!(syntax_error(p, "u"), "{p} should be a syntax error");
    }
}

#[test]
fn flags_parse_and_print() {
    let f = Flags::parse(&units("gimsuy")).expect("valid");
    assert!(f.global && f.ignore_case && f.multiline && f.dot_all && f.unicode && f.sticky && !f.has_indices);
    assert_eq!(f.text(), "gimsuy");
    assert_eq!(Flags::parse(&units("gg")), None);
    assert_eq!(Flags::parse(&units("x")), None);
    assert_eq!(Flags::parse(&units("uv")), None);
    assert_eq!(
        Flags::parse(&units("ydgsmiv")).map(|f| f.text()),
        Some("dgimsvy".to_string())
    );
}

#[test]
fn a_pattern_that_backtracks_for_ever_runs_out_of_fuel() {
    let prog = compile("(a+)+$", "").expect("compiles");
    let input = Chars::from_text(&format!("{}b", "a".repeat(40)));
    let mut b = Budget::new(200_000, u64::MAX);
    assert_eq!(regexp::find(&prog, &input, 0, false, &mut b), Err(Trap::OutOfFuel));
    // And it spent the same amount every time.
    let mut b2 = Budget::new(200_000, u64::MAX);
    assert_eq!(regexp::find(&prog, &input, 0, false, &mut b2), Err(Trap::OutOfFuel));
    assert_eq!(b.fuel_used(), b2.fuel_used());
}

#[test]
fn the_backtrack_stack_is_charged_and_given_back() {
    let prog = compile("(?:a|b)*c", "").expect("compiles");
    let input = Chars::from_text(&"ab".repeat(1500));
    let mut small = Budget::new(u64::MAX, 100_000);
    assert_eq!(
        regexp::find(&prog, &input, 0, false, &mut small),
        Err(Trap::OutOfMemory)
    );
    let mut big = Budget::new(u64::MAX, u64::MAX);
    assert!(regexp::find(&prog, &input, 0, false, &mut big).expect("fits").is_none());
    assert_eq!(big.mem_used(), 0, "the stack is released when the search ends");
}

#[test]
fn a_long_input_and_a_long_match_do_not_recurse() {
    let long = "a".repeat(200_000);
    let prog = compile("^(?:a|b)*$", "").expect("compiles");
    let caps = regexp::exec_unlimited(&prog, &Chars::from_text(&long), 0).expect("matches");
    assert_eq!(caps[1] as usize, long.len());
}

#[test]
fn deeply_nested_groups_are_refused_not_overflowed() {
    let pat = format!("{}a{}", "(".repeat(5000), ")".repeat(5000));
    assert!(stack::on_test_stack(|| syntax_error(&pat, "")));
}

#[test]
fn a_huge_repeat_count_does_not_expand_the_program() {
    let prog = compile("(?:ab){1000}", "").expect("compiles");
    assert!(prog.mem_bytes() < 2000);
    assert!(regexp::exec_unlimited(&prog, &Chars::from_text(&"ab".repeat(1000)), 0).is_some());
    assert!(regexp::exec_unlimited(&prog, &Chars::from_text(&"ab".repeat(999)), 0).is_none());
}

#[test]
fn case_folding_follows_the_simple_fold_not_a_round_trip_through_upper_case() {
    // The dotless i has an upper case (I) but folds to nothing else.
    assert_eq!(exec("I", "iu", "\u{131}"), None);
    assert_eq!(exec("i", "iu", "\u{131}"), None);
    assert_eq!(exec("\u{131}", "iu", "I"), None);
    assert!(exec("\u{131}", "iu", "\u{131}").is_some());
    // Letters whose full upper case is several characters still fold to their one-character
    // partners.
    assert!(exec("\u{390}", "iu", "\u{1fd3}").is_some());
    assert!(exec("\u{1f80}", "iu", "\u{1f88}").is_some());
    assert!(exec("\u{1f88}", "iu", "\u{1f80}").is_some());
    assert!(exec("\u{1ffc}", "iu", "\u{1ff3}").is_some());
    assert!(exec("\u{fb05}", "iu", "\u{fb06}").is_some());
    assert!(exec("[\u{1f88}]", "iu", "\u{1f80}").is_some());
    // Without the u flag the upper-case rule applies: these stay apart, and so does the dotless i.
    assert_eq!(exec("\u{1f80}", "i", "\u{1f88}"), None);
    assert_eq!(exec("\u{131}", "i", "I"), None);
}

/// Fuel for one match of `pat` against `input`, with the budget unlimited.
fn fuel_of(pat: &str, flags: &str, input: &str) -> u64 {
    let prog = compile(pat, flags).expect("compiles");
    let chars = Chars::from_text(input);
    let mut b = Budget::unlimited();
    let found = regexp::find(&prog, &chars, 0, false, &mut b).expect("no trap");
    assert!(found.is_some(), "/{pat}/ should match");
    b.fuel_used()
}

#[test]
fn a_backreference_is_charged_for_the_text_it_compares() {
    // Both patterns read 2,000 units for the second half. The plain one does it in 2,000
    // instructions; the backreference does it in one, so it has to be charged for the comparison
    // or a long capture would make a pattern's wall time far larger than its fuel.
    let input = "a".repeat(4000);
    let plain = fuel_of("^(a{2000})a{2000}$", "", &input);
    let back = fuel_of("^(a{2000})\\1$", "", &input);
    assert!(
        back >= 2000 + 400,
        "backreference fuel {back} does not cover the comparison"
    );
    assert!(
        back <= plain,
        "backreference {back} should not cost more than reading it out ({plain})"
    );
    // The charge grows with the capture, not with the number of instructions.
    let short = fuel_of("^(a{200})\\1$", "", &"a".repeat(400));
    assert!(back > 5 * short, "{back} vs {short}");
}

#[test]
fn clearing_many_captures_is_charged_by_how_many() {
    // Every iteration takes the cheap `x` branch, but the loop body holds many groups and each
    // iteration clears all of them: that scan is work the instructions do not show.
    let input = "x".repeat(4000);
    let few = fuel_of("^(?:(a)|x)*$", "", &input);
    let groups: String = (0..200).map(|_| "(a)").collect();
    let many = fuel_of(&format!("^(?:{groups}|x)*$"), "", &input);
    assert!(many > few * 8, "{many} vs {few}");
}

// ---- the v flag -------------------------------------------------------------------------

#[test]
fn v_flag_set_operations() {
    assert_eq!(m("^[[a-z]--[aeiou]]+$", "v", "bcd"), "\"bcd\"");
    assert_eq!(m("^[[a-z]--[aeiou]]+$", "v", "bad"), "null");
    assert_eq!(m("^[[a-m]&&[h-z]]+$", "v", "hijklm"), "\"hijklm\"");
    assert_eq!(m("^[\\w&&\\d&&[0-5]]+$", "v", "0123"), "\"0123\"");
    assert_eq!(m("^[a[b[c]]]+$", "v", "abc"), "\"abc\"");
    assert_eq!(m("^[^[a-c]d]$", "v", "e"), "\"e\"");
    assert_eq!(m("^[^[a-c]d]$", "v", "d"), "null");
    assert_eq!(m("^[^]$", "v", "\u{1F600}"), "\"\u{1F600}\"");
}

#[test]
fn v_flag_strings_match_longest_first_and_backtrack() {
    assert_eq!(m("[\\q{a|ab|abc}]", "v", "abcd"), "\"abc\"");
    assert_eq!(m("^[\\q{ab|a}]b?c$", "v", "abc"), "\"abc\"");
    assert_eq!(m("^[\\q{ab|a}]bc$", "v", "abc"), "\"abc\"");
    assert_eq!(m("^(?:[\\q{ab|a}]){3}$", "v", "aab"), "null");
    assert_eq!(m("^(?:[\\q{ab|a}]){2}$", "v", "aab"), "\"aab\"");
    assert_eq!(m("[\\q{}]", "v", "abc"), "\"\"");
    assert_eq!(m("^[\\q{|a}]", "v", "abc"), "\"a\"");
}

#[test]
fn v_flag_strings_match_backward_in_a_lookbehind() {
    // QuickJS 0.18 throws a TypeError for a class of strings in a lookbehind; this follows the
    // specification (each string is matched from its last character).
    assert_eq!(m("(?<=[\\q{abc|b}])d", "v", "xabcd"), "\"d\"");
    assert_eq!(m("(?<=[\\q{abc|b}])d", "v", "xabd"), "\"d\"");
    assert_eq!(m("(?<=[\\q{abc|ab}])d", "v", "abd"), "\"d\"");
    assert_eq!(m("(?<![\\q{abc|b}])d", "v", "xad"), "\"d\"");
    assert_eq!(m("(?<![\\q{abc|b}])d", "v", "xbd"), "null");
    assert_eq!(
        m("(?<=\\p{RGI_Emoji_Flag_Sequence})!", "v", "\u{1F1E9}\u{1F1EA}!"),
        "\"!\""
    );
    assert_eq!(m("(?<=\\p{RGI_Emoji_Flag_Sequence})!", "v", "\u{1F1E9}!"), "null");
}

#[test]
fn v_flag_a_negated_class_may_not_contain_strings_by_the_specification() {
    // `MayContainStrings` is a property of the pattern text: an intersection may contain strings
    // when both operands may, a subtraction when its first operand may. QuickJS 0.18 looks at the
    // result instead and accepts the first two.
    for p in [
        "[^\\q{ab}]",
        "[^\\q{}]",
        "[^[\\q{ab}]]",
        "[^\\q{ab}--\\q{ab}]",
        "[^\\q{ab}&&\\q{cd}]",
        "[^\\p{RGI_Emoji}]",
        "[^\\p{RGI_Emoji}&&\\p{RGI_Emoji}]",
        "\\P{RGI_Emoji}",
        "[\\P{Basic_Emoji}]",
    ] {
        assert!(syntax_error(p, "v"), "/{p}/v should be a syntax error");
    }
    for p in ["[^\\q{a}]", "[^\\q{a|b}]", "[^\\q{ab}&&a]", "[^\\q{a}--\\q{ab}]"] {
        assert!(compile(p, "v").is_ok(), "/{p}/v should compile");
    }
}

/// Outside a class the `v` flag changes nothing: `-`, `&&` and `!!` are ordinary characters, as in
/// `u` mode. QuickJS 0.18 rejects them (a bug), which is why the differential corpus leaves them out.
#[test]
fn v_flag_leaves_the_text_outside_a_class_alone() {
    assert_eq!(m("a-b", "v", "xa-b"), "\"a-b\"");
    assert_eq!(m("a--b", "v", "a--b"), "\"a--b\"");
    assert_eq!(m("a&&b", "v", "a&&b"), "\"a&&b\"");
    assert_eq!(m("a!!b", "v", "a!!b"), "\"a!!b\"");
    assert_eq!(m("[\\p{L}\\p{N}]--\\p{Nd}", "v", "a--7"), "\"a--7\"");
    assert_eq!(m("[\\p{L}\\p{N}]--\\p{Nd}", "v", "a--"), "null");
    assert_eq!(m("a-b", "u", "a-b"), "\"a-b\"");
}

#[test]
fn v_flag_syntax_characters_and_doubled_punctuators() {
    for p in [
        "[(]",
        "[)]",
        "[{]",
        "[}]",
        "[/]",
        "[-]",
        "[|]",
        "[a-]",
        "[-a]",
        "[a-b-c]",
        "[&&]",
        "[!!]",
        "[##]",
        "[$$]",
        "[%%]",
        "[**]",
        "[++]",
        "[,,]",
        "[..]",
        "[::]",
        "[;;]",
        "[<<]",
        "[==]",
        "[>>]",
        "[??]",
        "[@@]",
        "[a^^]",
        "[``]",
        "[~~]",
        "[a&&&b]",
        "[a&&b--c]",
        "[a--b&&c]",
        "[ab&&c]",
        "[a&&bc]",
        "[a-z&&b]",
        "[--a]",
        "[a--]",
        "[z-a]",
        "[\\d-a]",
        "[a-\\d]",
        "[a-[b]]",
        "\\q{a}",
        "[\\q{a]",
        "[\\q{(}]",
        "[\\q{a-b}]",
    ] {
        assert!(syntax_error(p, "v"), "/{p}/v should be a syntax error");
    }
    for p in [
        "[\\(\\)\\[\\]\\{\\}\\/\\-\\|]",
        "[\\&\\!\\#\\%\\,\\:\\;\\<\\=\\>\\@\\`\\~]",
        "[a!b]",
        "[a&b]",
        "[\\q{\\|\\}}]",
        "[\\b]",
        "[\\q{\\b}]",
    ] {
        assert!(compile(p, "v").is_ok(), "/{p}/v should compile");
    }
}

#[test]
fn v_flag_ignore_case_complements_the_folded_characters() {
    // `\P{Lu}` and `[^\p{Lu}]` ignoring case in v mode are the complement of the folded set, so
    // neither matches a letter; in u mode the complement is of the unfolded set and matches.
    assert_eq!(m("^\\P{Lu}$", "iv", "A"), "null");
    assert_eq!(m("^\\P{Lu}$", "iv", "a"), "null");
    assert_eq!(m("^\\P{Lu}$", "iu", "A"), "\"A\"");
    assert_eq!(m("^[^\\p{Lu}]$", "iv", "a"), "null");
    assert_eq!(m("^[^\\p{Lu}]$", "iu", "A"), "null");
    assert_eq!(m("^\\P{Lu}$", "iv", "1"), "\"1\"");
    assert_eq!(m("^[\\p{Lu}--[A-Z]]$", "iv", "a"), "null");
    assert_eq!(m("^[\\q{abc}]$", "iv", "ABC"), "\"ABC\"");
    assert_eq!(m("^[\\q{abc|x}--\\q{ABC}]$", "iv", "abc"), "null");
}

#[test]
fn v_flag_properties_of_strings() {
    assert_eq!(
        m("^\\p{RGI_Emoji}$", "v", "\u{1F44D}\u{1F3FD}"),
        "\"\u{1F44D}\u{1F3FD}\""
    );
    assert_eq!(m("^\\p{RGI_Emoji}$", "v", "\u{1F1EB}\u{1F1EB}"), "null");
    assert_eq!(
        m("^\\p{Emoji_Keycap_Sequence}$", "v", "#\u{FE0F}\u{20E3}"),
        format!("{:?}", "#\u{FE0F}\u{20E3}")
    );
    assert_eq!(
        m("\\p{RGI_Emoji}", "v", "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}x"),
        format!("{:?}", "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}")
    );
    for p in [
        "\\p{RGI_Emoji}",
        "\\p{Basic_Emoji}",
        "[\\p{RGI_Emoji}]",
        "\\p{RGI_Emoji=Yes}",
    ] {
        assert!(syntax_error(p, "u"), "/{p}/u should be a syntax error");
    }
    assert!(syntax_error("\\p{rgi_emoji}", "v"));
}

#[test]
fn v_flag_nesting_is_bounded() {
    let deep = format!("{}x{}", "[".repeat(5000), "]".repeat(5000));
    assert!(syntax_error(&deep, "v"));
    let ok = format!("{}x{}", "[".repeat(50), "]".repeat(50));
    assert_eq!(m(&ok, "v", "x"), "\"x\"");
}

#[test]
fn v_flag_huge_string_disjunctions_do_not_recurse_with_their_length() {
    let long = "a".repeat(5000);
    let pat = format!("^[\\q{{{long}|b}}]$");
    assert_eq!(m(&pat, "v", &long), format!("\"{long}\""));
    assert_eq!(m(&pat, "v", "b"), "\"b\"");
    assert_eq!(m(&pat, "v", &long[1..]), "null");
}

// ---- runs of one character and first-character dispatch ---------------------------------

/// The fuel and the peak memory `pat` costs on `input` (the budget has room for both).
fn cost(pat: &str, flags: &str, input: &str) -> (u64, Option<Vec<u32>>) {
    let prog = compile(pat, flags).expect("compiles");
    let mut b = Budget::new(u64::MAX, u64::MAX);
    let r = regexp::find(&prog, &Chars::from_text(input), 0, false, &mut b).expect("fits");
    (b.fuel_used(), r)
}

#[test]
fn a_loop_over_one_character_keeps_one_backtrack_entry() {
    // A greedy loop that has to give characters back used to keep two entries per character; a
    // run keeps one in all, so a long input fits in a small memory budget.
    let input = "a".repeat(300_000);
    for pat in ["^a*b", "^[a-c]+b", "^.*b", "^a{2,}b", "^a*?b", "^[^b]*?c"] {
        let prog = compile(pat, "").expect("compiles");
        let mut small = Budget::new(u64::MAX, 300_000);
        assert_eq!(
            regexp::find(&prog, &Chars::from_text(&input), 0, true, &mut small),
            Ok(None),
            "/{pat}/ fits in 300 KB on 300,000 characters"
        );
        assert_eq!(small.mem_used(), 0);
    }
}

#[test]
fn a_run_is_charged_for_what_it_reads_and_gives_back() {
    let (read, _) = cost("^a*", "", &"a".repeat(10_000));
    assert!(
        (10_000..40_000).contains(&read),
        "reading 10,000 characters costs about that many: {read}"
    );
    // Giving every character back is charged too, so it cannot be free.
    let (back, r) = cost("^a*b", "", &"a".repeat(10_000));
    assert!(r.is_none());
    assert!(
        back > read + 9_000,
        "the way back costs a step a character: {back} against {read}"
    );
    // The cost of a search that tries every start grows with the square, not faster.
    let (twice, _) = cost("a*b", "", &"a".repeat(2_000));
    let (four, _) = cost("a*b", "", &"a".repeat(4_000));
    assert!(four < twice * 5, "{four} against {twice}");
}

#[test]
fn a_run_counts_its_minimum_and_its_maximum() {
    assert_eq!(m("^a{2,3}", "", "aaaaa"), "\"aaa\"");
    assert_eq!(m("^a{2,3}?", "", "aaaaa"), "\"aa\"");
    assert_eq!(m("^a{2,3}", "", "a"), "null");
    assert_eq!(m("^a{0,2}b", "", "aab"), "\"aab\"");
    assert_eq!(m("^a{0}b", "", "b"), "\"b\"");
    assert_eq!(m("^(a*)(a{2})", "", "aaaa"), "\"aaaa\",\"aa\",\"aa\"");
    assert_eq!(m("^(a*?)(a{2})(a*)", "", "aaaa"), "\"aaaa\",\"\",\"aa\",\"aa\"");
    assert_eq!(m("^a*?$", "", "aaa"), "\"aaa\"");
    assert_eq!(m("(?:a*)*b", "", "aab"), "\"aab\"");
}

#[test]
fn a_run_steps_back_over_a_surrogate_pair_whole() {
    // In unicode mode the run takes pairs as one character and gives them back whole.
    assert_eq!(
        m("^.*\\u{1F600}", "u", "\u{1F600}\u{1F600}\u{1F600}"),
        "\"\u{1F600}\u{1F600}\u{1F600}\""
    );
    assert_eq!(m("^.*(.)$", "u", "a\u{1F600}"), "\"a\u{1F600}\",\"\u{1F600}\"");
    // Without it the halves are separate characters: the whole input still matches.
    assert_eq!(
        exec("^.*(.)$", "", "a\u{1F600}").map(|v| v[0].clone()),
        Some(Some("a\u{1F600}".to_string()))
    );
    // A search that starts between the halves of a pair starts at the pair, so a run never begins
    // in the middle of one (and the clamp in `Bt::Run` only guards the run's own start).
    assert_eq!(
        exec_from("[\\ude00]*", "u", "\u{1F600}", 1).map(|v| v[0].clone()),
        Some(Some(String::new()))
    );
}

#[test]
fn a_big_class_of_strings_is_matched_by_its_first_character() {
    let alts = "ab|bb|cb|db|eb|fb|gb|hb|ib|jb|a|j";
    let pat = format!("[\\q{{{alts}}}]");
    // Every string is found, the longest first, and the shorter ones are tried after it fails.
    assert_eq!(m(&pat, "v", "xab"), "\"ab\"");
    assert_eq!(m(&pat, "v", "xaa"), "\"a\"");
    // `ab` fits first and leaves no `b`, so the shorter `a` is tried and the match is `a` then `b`.
    assert_eq!(m(&format!("^{pat}b"), "v", "ab"), "\"ab\"");
    assert_eq!(m(&format!("^{pat}b$"), "v", "bb"), "null");
    assert_eq!(m(&format!("^{pat}b$"), "v", "bbb"), "\"bbb\"");
    assert_eq!(m(&format!("^{pat}b"), "v", "abb"), "\"abb\"");
    assert_eq!(m(&format!("^{pat}$"), "iv", "JB"), "\"JB\"");
    // Looking at the next character instead of trying each string costs a few steps a position,
    // not one per string.
    let (fuel, r) = cost(&pat, "v", &"zzzz".repeat(500));
    assert!(r.is_none());
    assert!(fuel < 8_000, "2,000 positions cost {fuel}");
    // The emoji list (about 1,400 strings) is the same: a position costs a few steps.
    let (fuel, r) = cost("\\p{RGI_Emoji}", "v", &"abcd".repeat(500));
    assert!(r.is_none());
    assert!(fuel < 12_000, "2,000 positions cost {fuel}");
}

#[test]
fn a_match_that_starts_in_the_middle_of_a_pair_starts_at_the_pair() {
    // In unicode mode a position between the halves of a surrogate pair is the pair, as in QuickJS
    // and the other engines: sticky or not, the match starts at the pair.
    let pair = "\u{1F600}";
    let caps = |pat: &str, flags: &str, input: &str, from: usize| {
        let prog = compile(pat, flags).expect("compiles");
        regexp::exec_unlimited(&prog, &Chars::from_text(input), from).map(|c| (c[0], c[1]))
    };
    assert_eq!(caps(".", "uy", pair, 1), Some((0, 2)));
    assert_eq!(caps("\\u{1F600}", "uy", pair, 1), Some((0, 2)));
    assert_eq!(caps("(?:)", "uy", pair, 1), Some((0, 0)));
    assert_eq!(caps(".", "vy", pair, 1), Some((0, 2)));
    assert_eq!(caps("x", "ug", "\u{1F600}x", 1), Some((2, 3)));
    // A lone half is still a character of its own, and without the flag the halves are separate.
    assert_eq!(caps("\\ude00", "uy", pair, 1), None);
    assert_eq!(caps(".", "y", pair, 1), Some((1, 2)));
    // Past the end, and at the start of the pair, nothing moves.
    assert_eq!(caps(".", "uy", pair, 2), None);
    assert_eq!(caps(".", "uy", pair, 0), Some((0, 2)));
}
