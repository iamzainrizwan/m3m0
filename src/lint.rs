//! `:wl`: a Claude pass over the staged rems before they're committed.
//! Claude (Sonnet, `claude -p`, no tools) gets the pages holding the staged
//! rems in deck syntax plus the module's term names, and returns fixed text
//! for the rems that need it: typos, formatting, [[links]] to existing terms.
//! It may touch an unstaged rem on the same page only when a fix makes it
//! inconsistent. The fixes come back as staged Updates (one undo group) and
//! `:diff` opens on them, so nothing goes to RemNote until enter.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};

/// One rem Claude wants changed.
pub struct Fix {
    pub id: String,
    pub text: String,
    pub why: String,
}

const INSTRUCTIONS: &str = "You're proofreading Zain's RemNote notes before they sync. The pages below are in m3m0's deck syntax, \
one rem per line as `id | depth | text`; rems marked `*` were just written or edited.\n\n\
Fix the `*` rems: typos and spelling (British English), formatting (maths as inline LaTeX between single dollar signs, \
**bold** for the defined term where the rest of the page does that, consistent spacing around card markers), and add \
[[Name]] links where a term from the TERMS list is mentioned (first mention in a rem only; only names from the list, \
spelled exactly as listed; never link a rem to itself). Don't change meaning, tone or wording beyond the fix, don't add \
content, don't reorder. Change a rem without `*` only when a fix to a `*` rem makes it inconsistent (the same term \
spelled two ways, say).\n\n\
Deck syntax: `front :: back` concept card, `front ;; back` descriptor, `front >> back` basic card, `front <> back` both \
ways, `front >>>` multi-line card (its children are the answer), `{{text}}` cloze, `[[Name]]` reference, `$x$` LaTeX, \
`**b**` bold, `*i*` italic, `` `c` `` code, `# `/`## `/`### ` heading, a line starting with ``` is a code block (leave it). \
Keep every existing [[ref]], {{cloze}} and card marker exactly.\n\n\
Reply with only a JSON array of the rems you changed, nothing else: \
[{\"id\": \"...\", \"text\": \"the whole new line in deck syntax\", \"why\": \"a few words\"}]. Reply [] if nothing needs fixing.";

/// Run Claude on `pages` (the `id | depth | text` lines) with `terms`; the
/// receiver gets the fixes or an error.
pub fn start(pages: String, terms: Vec<String>, repaint: impl Fn() + Send + 'static) -> Receiver<Result<Vec<Fix>, String>> {
    let (tx, rx) = channel();
    let prompt = format!("{INSTRUCTIONS}\n\nTERMS:\n{}\n\nPAGES:\n{pages}", terms.join("\n"));
    std::thread::spawn(move || {
        let _ = tx.send(run(&prompt));
        repaint();
    });
    rx
}

fn run(prompt: &str) -> Result<Vec<Fix>, String> {
    let mut child = Command::new(crate::chat::claude_bin())
        .current_dir(std::env::temp_dir())
        .args(["-p", "--model", "sonnet", "--output-format", "json"])
        // no user hooks (Discord, screensaver), no tools: text in, text out
        .args(["--setting-sources", "", "--tools", ""])
        .env_remove("CLAUDECODE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("couldn't run claude ({}): {e}", crate::chat::claude_bin().display()))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(prompt.as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|_| {
        let err = String::from_utf8_lossy(&out.stderr);
        format!("claude gave no answer: {}", err.lines().last().unwrap_or("").trim())
    })?;
    if v["is_error"].as_bool() == Some(true) {
        return Err(format!("claude: {}", v["result"].as_str().unwrap_or("error")));
    }
    parse(v["result"].as_str().unwrap_or_default())
}

/// The JSON array in Claude's reply (it may wrap it in a code fence).
pub fn parse(reply: &str) -> Result<Vec<Fix>, String> {
    let (Some(a), Some(z)) = (reply.find('['), reply.rfind(']')) else {
        return Err("claude's reply had no list of fixes".into());
    };
    let list: Vec<serde_json::Value> = serde_json::from_str(&reply[a..=z]).map_err(|e| format!("couldn't read claude's fixes: {e}"))?;
    Ok(list
        .into_iter()
        .filter_map(|f| {
            Some(Fix {
                id: f["id"].as_str()?.trim().to_owned(),
                text: f["text"].as_str()?.to_owned(),
                why: f["why"].as_str().unwrap_or_default().to_owned(),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_fenced_reply() {
        let f = super::parse("```json\n[{\"id\": \"a1\", \"text\": \"Event :: any subset\", \"why\": \"typo\"}]\n```").unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].id, "a1");
        assert!(super::parse("[]").unwrap().is_empty());
    }
}
