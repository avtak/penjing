//! What an update left for later, and why: the engine's "Waits: NAME: REASON" lines (src/update.rs). Kept until the next
//! try, so the app's row in Updates says what to do.

/// The jobs that update every source; any other label is one app's name.
pub const ALL: &str = "Update all";

#[derive(Default)]
pub struct Waits(Vec<String>);

impl Waits {
    /// Takes what a job printed. Returns how it ended for these apps, in a few words; "" when nothing waits.
    pub fn after(&mut self, label: &str, printed: &str) -> String {
        let new: Vec<String> = printed.lines().filter_map(|l| l.strip_prefix("Waits: ")).map(str::to_string).collect();
        let told = match new.as_slice() {
            [] => String::new(),
            // One app: its row says why.
            [one] => format!("{} waits.", one.split(": ").next().unwrap_or(one)),
            more => format!("{} apps wait.", more.len()),
        };
        self.0.retain(|old| label != ALL && of(old, label).is_none() && !new.contains(old));
        self.0.extend(new);
        told
    }

    /// Why the app of this name (or this id) waits.
    pub fn why(&self, name: &str, id: &str) -> Option<&str> {
        self.0.iter().find_map(|l| of(l, name).or_else(|| of(l, id)))
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

fn of<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    line.strip_prefix(name)?.strip_prefix(": ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_stays_until_the_next_try() {
        let mut w = Waits::default();
        let said = "== Apps\nWaits: DeepSeek Harness: building needs 7 GB: close some apps.\nEverything else is OK.\n";
        assert_eq!(w.after(ALL, said), "DeepSeek Harness waits.");
        assert_eq!(w.why("DeepSeek Harness", "dsh"), Some("building needs 7 GB: close some apps."));
        assert_eq!(w.why("DeepSeek", "x"), None, "part of a name is not the name");
        assert_eq!(w.after("T3 Code", "Waits: t3code: it is open.\n"), "t3code waits.");
        assert_eq!(w.why("T3 Code", "t3code"), Some("it is open."), "by its id too");
        assert!(w.why("DeepSeek Harness", "dsh").is_some(), "another app's try changes nothing here");
        assert_eq!(w.after("DeepSeek Harness", "updated"), "");
        assert_eq!(w.why("DeepSeek Harness", "dsh"), None);
        assert_eq!(w.after(ALL, "Waits: A: open\nWaits: B: open\n"), "2 apps wait.");
        w.after(ALL, "");
        assert_eq!(w.why("A", "a"), None);
    }
}
