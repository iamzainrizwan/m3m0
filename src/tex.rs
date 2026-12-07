//! LaTeX autocomplete inside `$...$`: typing `\mathr` offers `\mathrm{}`.
//! Commands come from a built-in list (KaTeX's common maths commands, the set
//! his nvim gets from friendly-snippets) plus every command used in his notes,
//! most used first. Picking one writes its body; `§` marks where the caret
//! goes, and tab jumps on to the next `§`.

use crate::kb::Kb;
use std::collections::HashMap;

/// (command, body). `§` = a tab stop; a body without one puts the caret at the end.
pub const COMMANDS: &[(&str, &str)] = &[
    // structures
    ("frac", "\\frac{§}{§}"),
    ("dfrac", "\\dfrac{§}{§}"),
    ("tfrac", "\\tfrac{§}{§}"),
    ("binom", "\\binom{§}{§}"),
    ("sqrt", "\\sqrt{§}"),
    ("sum", "\\sum_{§}^{§}"),
    ("prod", "\\prod_{§}^{§}"),
    ("int", "\\int_{§}^{§}"),
    ("lim", "\\lim_{§}"),
    ("bigcup", "\\bigcup_{§}"),
    ("bigcap", "\\bigcap_{§}"),
    ("left(", "\\left( § \\right)"),
    ("left[", "\\left[ § \\right]"),
    ("left\\{", "\\left\\{ § \\right\\}"),
    ("left|", "\\left| § \\right|"),
    ("overset", "\\overset{§}{§}"),
    ("underset", "\\underset{§}{§}"),
    ("overbrace", "\\overbrace{§}^{§}"),
    ("underbrace", "\\underbrace{§}_{§}"),
    ("begin{cases}", "\\begin{cases} § \\end{cases}"),
    ("begin{pmatrix}", "\\begin{pmatrix} § \\end{pmatrix}"),
    ("begin{bmatrix}", "\\begin{bmatrix} § \\end{bmatrix}"),
    ("begin{aligned}", "\\begin{aligned} § \\end{aligned}"),
    // fonts and accents
    ("mathrm", "\\mathrm{§}"),
    ("mathbf", "\\mathbf{§}"),
    ("mathbb", "\\mathbb{§}"),
    ("mathcal", "\\mathcal{§}"),
    ("mathsf", "\\mathsf{§}"),
    ("mathit", "\\mathit{§}"),
    ("mathtt", "\\mathtt{§}"),
    ("mathfrak", "\\mathfrak{§}"),
    ("text", "\\text{§}"),
    ("textbf", "\\textbf{§}"),
    ("textit", "\\textit{§}"),
    ("texttt", "\\texttt{§}"),
    ("operatorname", "\\operatorname{§}"),
    ("boldsymbol", "\\boldsymbol{§}"),
    ("hat", "\\hat{§}"),
    ("bar", "\\bar{§}"),
    ("overline", "\\overline{§}"),
    ("underline", "\\underline{§}"),
    ("tilde", "\\tilde{§}"),
    ("widetilde", "\\widetilde{§}"),
    ("widehat", "\\widehat{§}"),
    ("vec", "\\vec{§}"),
    ("dot", "\\dot{§}"),
    ("ddot", "\\ddot{§}"),
    // greek
    ("alpha", "\\alpha"),
    ("beta", "\\beta"),
    ("gamma", "\\gamma"),
    ("delta", "\\delta"),
    ("epsilon", "\\epsilon"),
    ("varepsilon", "\\varepsilon"),
    ("zeta", "\\zeta"),
    ("eta", "\\eta"),
    ("theta", "\\theta"),
    ("vartheta", "\\vartheta"),
    ("iota", "\\iota"),
    ("kappa", "\\kappa"),
    ("lambda", "\\lambda"),
    ("mu", "\\mu"),
    ("nu", "\\nu"),
    ("xi", "\\xi"),
    ("pi", "\\pi"),
    ("rho", "\\rho"),
    ("sigma", "\\sigma"),
    ("tau", "\\tau"),
    ("upsilon", "\\upsilon"),
    ("phi", "\\phi"),
    ("varphi", "\\varphi"),
    ("chi", "\\chi"),
    ("psi", "\\psi"),
    ("omega", "\\omega"),
    ("Gamma", "\\Gamma"),
    ("Delta", "\\Delta"),
    ("Theta", "\\Theta"),
    ("Lambda", "\\Lambda"),
    ("Xi", "\\Xi"),
    ("Pi", "\\Pi"),
    ("Sigma", "\\Sigma"),
    ("Phi", "\\Phi"),
    ("Psi", "\\Psi"),
    ("Omega", "\\Omega"),
    // relations and operators
    ("leq", "\\leq"),
    ("geq", "\\geq"),
    ("neq", "\\neq"),
    ("le", "\\le"),
    ("ge", "\\ge"),
    ("approx", "\\approx"),
    ("equiv", "\\equiv"),
    ("sim", "\\sim"),
    ("simeq", "\\simeq"),
    ("cong", "\\cong"),
    ("propto", "\\propto"),
    ("ll", "\\ll"),
    ("gg", "\\gg"),
    ("in", "\\in"),
    ("notin", "\\notin"),
    ("ni", "\\ni"),
    ("subset", "\\subset"),
    ("subseteq", "\\subseteq"),
    ("subsetneq", "\\subsetneq"),
    ("supset", "\\supset"),
    ("supseteq", "\\supseteq"),
    ("cup", "\\cup"),
    ("cap", "\\cap"),
    ("setminus", "\\setminus"),
    ("emptyset", "\\emptyset"),
    ("varnothing", "\\varnothing"),
    ("times", "\\times"),
    ("cdot", "\\cdot"),
    ("cdots", "\\cdots"),
    ("ldots", "\\ldots"),
    ("dots", "\\dots"),
    ("vdots", "\\vdots"),
    ("ddots", "\\ddots"),
    ("div", "\\div"),
    ("pm", "\\pm"),
    ("mp", "\\mp"),
    ("circ", "\\circ"),
    ("oplus", "\\oplus"),
    ("otimes", "\\otimes"),
    ("wedge", "\\wedge"),
    ("vee", "\\vee"),
    ("land", "\\land"),
    ("lor", "\\lor"),
    ("lnot", "\\lnot"),
    ("neg", "\\neg"),
    ("forall", "\\forall"),
    ("exists", "\\exists"),
    ("nexists", "\\nexists"),
    ("top", "\\top"),
    ("bot", "\\bot"),
    ("vdash", "\\vdash"),
    ("models", "\\models"),
    ("mid", "\\mid"),
    ("nmid", "\\nmid"),
    ("parallel", "\\parallel"),
    ("perp", "\\perp"),
    ("infty", "\\infty"),
    ("partial", "\\partial"),
    ("nabla", "\\nabla"),
    ("ell", "\\ell"),
    ("hbar", "\\hbar"),
    ("prime", "\\prime"),
    ("angle", "\\angle"),
    ("triangle", "\\triangle"),
    ("star", "\\star"),
    ("ast", "\\ast"),
    ("bullet", "\\bullet"),
    ("quad", "\\quad"),
    ("qquad", "\\qquad"),
    // arrows
    ("to", "\\to"),
    ("gets", "\\gets"),
    ("mapsto", "\\mapsto"),
    ("rightarrow", "\\rightarrow"),
    ("leftarrow", "\\leftarrow"),
    ("leftrightarrow", "\\leftrightarrow"),
    ("Rightarrow", "\\Rightarrow"),
    ("Leftarrow", "\\Leftarrow"),
    ("Leftrightarrow", "\\Leftrightarrow"),
    ("implies", "\\implies"),
    ("impliedby", "\\impliedby"),
    ("iff", "\\iff"),
    ("uparrow", "\\uparrow"),
    ("downarrow", "\\downarrow"),
    ("longrightarrow", "\\longrightarrow"),
    ("hookrightarrow", "\\hookrightarrow"),
    // delimiters
    ("langle", "\\langle"),
    ("rangle", "\\rangle"),
    ("lfloor", "\\lfloor"),
    ("rfloor", "\\rfloor"),
    ("lceil", "\\lceil"),
    ("rceil", "\\rceil"),
    ("lvert", "\\lvert"),
    ("rvert", "\\rvert"),
    ("{", "\\{ § \\}"),
    // functions
    ("log", "\\log"),
    ("ln", "\\ln"),
    ("exp", "\\exp"),
    ("sin", "\\sin"),
    ("cos", "\\cos"),
    ("tan", "\\tan"),
    ("max", "\\max"),
    ("min", "\\min"),
    ("arg", "\\arg"),
    ("argmax", "\\operatorname{argmax}"),
    ("argmin", "\\operatorname{argmin}"),
    ("sup", "\\sup"),
    ("inf", "\\inf"),
    ("det", "\\det"),
    ("gcd", "\\gcd"),
    ("deg", "\\deg"),
    ("Pr", "\\Pr"),
    ("bmod", "\\bmod"),
    ("pmod", "\\pmod{§}"),
];

/// Commands used in the notes (`\name`, inside or outside `$`), with how often.
pub fn used(kb: &Kb) -> Vec<(String, u32)> {
    let mut n: HashMap<String, u32> = HashMap::new();
    for d in kb.q.values() {
        for side in ["key", "value"] {
            let t = kb.text(d.get(side), false);
            let cs: Vec<char> = t.chars().collect();
            let mut i = 0;
            while i < cs.len() {
                if cs[i] == '\\' {
                    let j = (i + 1..cs.len()).find(|&j| !cs[j].is_ascii_alphabetic()).unwrap_or(cs.len());
                    if j > i + 2 {
                        *n.entry(cs[i + 1..j].iter().collect()).or_default() += 1;
                    }
                    i = j;
                } else {
                    i += 1;
                }
            }
        }
    }
    let mut v: Vec<(String, u32)> = n.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

/// The `\name` being typed right before the caret: (char index of the `\`, name so far).
pub fn typing(upto: &str) -> Option<(usize, String)> {
    let cs: Vec<char> = upto.chars().collect();
    let mut i = cs.len();
    while i > 0 && cs[i - 1].is_ascii_alphabetic() {
        i -= 1;
    }
    if i == 0 || cs[i - 1] != '\\' || i == cs.len() {
        return None;
    }
    // `\\` is a line break, not a command
    if i >= 2 && cs[i - 2] == '\\' {
        return None;
    }
    Some((i - 1, cs[i..].iter().collect()))
}

/// Up to `max` (name, body) completions for `\prefix`: commands from the notes
/// (most used first) then the built-in list; exact-case prefix matches before
/// case-insensitive ones. A finished command (`\alpha` typed out) isn't offered again.
pub fn complete(used: &[(String, u32)], prefix: &str, max: usize) -> Vec<(String, String)> {
    let body = |name: &str| COMMANDS.iter().find(|c| c.0 == name).map(|c| c.1.to_owned()).unwrap_or_else(|| format!("\\{name}"));
    let pl = prefix.to_lowercase();
    let mut out: Vec<(String, String)> = vec![];
    let push = |name: &str, out: &mut Vec<(String, String)>| {
        if name.len() > prefix.len() && !out.iter().any(|o| o.0 == name) {
            out.push((name.to_owned(), body(name)));
        }
    };
    for exact in [true, false] {
        let hit = |name: &str| if exact { name.starts_with(prefix) } else { name.to_lowercase().starts_with(&pl) };
        for (name, _) in used {
            if hit(name) {
                push(name, &mut out);
            }
        }
        for (name, _) in COMMANDS {
            if hit(name) {
                push(name, &mut out);
            }
        }
    }
    out.truncate(max);
    out
}

/// Write `body` over `\prefix` (chars `start..end` of `text`). Returns the new
/// text, the caret, and the remaining tab stops as distances from the end.
pub fn apply(text: &str, start: usize, end: usize, body: &str) -> (String, usize, Vec<usize>) {
    let cs: Vec<char> = text.chars().collect();
    let before: String = cs[..start].iter().collect();
    let after: String = cs[end..].iter().collect();
    let mut ins = String::new();
    let mut stops = vec![];
    for c in body.chars() {
        if c == '§' {
            stops.push(start + ins.chars().count());
        } else {
            ins.push(c);
        }
    }
    let out = format!("{before}{ins}{after}");
    let total = out.chars().count();
    let caret = stops.first().copied().unwrap_or(start + ins.chars().count());
    let rest = stops.iter().skip(1).map(|s| total - s).collect();
    (out, caret, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_and_places_caret() {
        let used = vec![("mathsf".to_owned(), 9), ("mathrm".to_owned(), 3)];
        let c = complete(&used, "math", 6);
        assert_eq!(c[0].0, "mathsf");
        assert_eq!(c[1].0, "mathrm");
        assert_eq!(complete(&used, "mathr", 6)[0], ("mathrm".to_owned(), "\\mathrm{§}".to_owned()));
        assert_eq!(typing("$x + \\fr"), Some((5, "fr".to_owned())));
        assert_eq!(typing("$x \\\\ab"), None);
        assert_eq!(typing("$x \\"), None);
        let (t, caret, rest) = apply("$\\fr$ end", 1, 4, "\\frac{§}{§}");
        assert_eq!(t, "$\\frac{}{}$ end");
        assert_eq!(caret, 7);
        // the second stop, counted from the end: "}$ end" is 6 chars after it
        assert_eq!(rest, vec![6]);
    }
}
