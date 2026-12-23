//! Names never decide (tally 2.3.2, ruling 83; #287; L §5.14.1, E §4.3): the texts of
//! `names/names.tsv`, whose rules are due on one day and read each other, each run under every
//! order of its rules' names. Whatever the names, the same amounts and the same register. No
//! answer is stored: a text's run under its own names is what every other order must print.
//! There is one table of names, `POOL`; the text is otherwise the same, line for line.
//! `names/names.py` runs the same list on refcore and says how an output is read. A row held for
//! the engine is run and named beside a failure, and fails nothing. It runs by default, so
//! `check quick` holds it.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use tally_runner::corpus::pack;
    use tally_runner::engine::run_args;
    use tally_runner::names_texts::TEXTS;

    const LIST: &str = include_str!("../../names/names.tsv");
    /// The names the rules take, each order another way round.
    const POOL: [&str; 4] = ["nma", "nmb", "nmc", "nmd"];

    /// `text` with each word that `table` holds replaced.
    fn renamed(text: &str, table: &BTreeMap<&str, &str>) -> String {
        let mut out = String::with_capacity(text.len());
        let mut word = String::new();
        // a last mark ends the last word
        for c in text.chars().chain(['\n']) {
            if c.is_alphanumeric() || c == '_' {
                word.push(c);
                continue;
            }
            out.push_str(table.get(word.as_str()).copied().unwrap_or(&word));
            word.clear();
            out.push(c);
        }
        out.pop();
        out
    }

    /// A reality with its rules renamed: every word `table` holds, but in a quoted string.
    fn turned(text: &str, table: &BTreeMap<&str, &str>) -> String {
        let parts: Vec<String> = text
            .split('"')
            .enumerate()
            .map(|(i, part)| {
                if i % 2 == 0 {
                    renamed(part, table)
                } else {
                    part.to_owned()
                }
            })
            .collect();
        parts.join("\"")
    }

    /// Every order of `names`.
    fn orders<'a>(names: &[&'a str]) -> Vec<Vec<&'a str>> {
        if names.is_empty() {
            return vec![Vec::new()];
        }
        names
            .iter()
            .flat_map(|first| {
                let rest: Vec<&str> = names.iter().filter(|n| *n != first).copied().collect();
                orders(&rest).into_iter().map(move |later| {
                    let mut order = vec![*first];
                    order.extend(later);
                    order
                })
            })
            .collect()
    }

    /// The answers of an output, each a first line and its register, sorted. A warning's and a
    /// refusal's words are read without their order, and a refusal without its line of the text:
    /// of two rules that read each other it names first the one whose name comes first.
    fn read(out: &str) -> Vec<Vec<String>> {
        let mut asks: Vec<Vec<String>> = Vec::new();
        for line in out.lines() {
            let line = if line.starts_with("warning") || line.contains("refused: ") {
                let mut words: Vec<String> = line
                    .split([' ', ','])
                    .filter(|w| !w.is_empty() && !w.starts_with("(x.tally:"))
                    .map(str::to_owned)
                    .collect();
                words.sort();
                let indent = if line.starts_with(' ') { " " } else { "" };
                format!("{indent}{}", words.join(" "))
            } else {
                line.to_owned()
            };
            match asks.last_mut() {
                Some(ask) if line.starts_with(' ') => ask.push(line),
                _ => asks.push(vec![line]),
            }
        }
        for ask in &mut asks {
            if let Some(register) = ask.get_mut(1..) {
                register.sort();
            }
        }
        asks.sort();
        asks
    }

    fn run(text: &str) -> String {
        run_args(
            &["run".to_owned(), "x.tally".to_owned()],
            &pack(&[("x.tally", text)]),
        )
        .out
    }

    #[test]
    fn names_never_decide() {
        let mut runs = 0_usize;
        let mut broken: Vec<String> = Vec::new();
        let mut waits: Vec<String> = Vec::new();
        let rows: Vec<Vec<&str>> = LIST
            .lines()
            .skip(1)
            .map(|l| l.split('\t').collect())
            .collect();
        assert_eq!(rows.len(), TEXTS.len(), "names.py wrote names.tsv's texts");
        for (row, (path, text)) in rows.iter().zip(TEXTS.iter()) {
            let [listed, names, held, _] = row.as_slice() else {
                panic!("names.tsv: not four cells: {row:?}");
            };
            assert_eq!(listed, path, "names.tsv and names_texts.rs in one order");
            let own: Vec<&str> = names.split(' ').collect();
            let given = POOL.get(..own.len()).expect("a name for each rule");
            let said = read(&run(text));
            assert!(!said.is_empty(), "{path} prints something");
            let mut differ: Vec<String> = Vec::new();
            for order in orders(given) {
                let new = own.iter().copied().zip(order.iter().copied()).collect();
                let back = order.iter().copied().zip(own.iter().copied()).collect();
                let got = read(&renamed(&run(&turned(text, &new)), &back));
                runs += 1;
                if got != said {
                    let line = got.iter().find(|a| !said.contains(a));
                    differ.push(format!("{path} as {}: {line:?}", order.join(" ")));
                }
            }
            if held.contains("engine") {
                waits.push(format!("{path} ({held}), {} orders turn", differ.len()));
            } else {
                broken.extend(differ);
            }
        }
        assert!(runs > 300, "{runs} runs");
        assert!(
            broken.is_empty(),
            "{} runs of {runs} depend on the names:\n{}\nheld: {}",
            broken.len(),
            broken.join("\n"),
            waits.join("; ")
        );
    }

    /// The reading has teeth: an amount or a register line that turned with the names is seen.
    #[test]
    fn names_reading_sees_what_turned() {
        let own = "qa: 90.00 PLN\n  unfulfilled: ra\nwarning: WARN-X rb and ra\n";
        let table: BTreeMap<&str, &str> = [("nma", "ra"), ("nmb", "rb")].into_iter().collect();
        let same = "qa: 90.00 PLN\n  unfulfilled: nma\nwarning: WARN-X nma and nmb\n";
        assert_eq!(read(own), read(&renamed(same, &table)), "alike");
        for other in [
            "qa: 80.00 PLN\n  unfulfilled: nma\nwarning: WARN-X nma and nmb\n",
            "qa: 90.00 PLN\n  unfulfilled: nmb\nwarning: WARN-X nma and nmb\n",
            "qa: 90.00 PLN\nwarning: WARN-X nma and nmb\n",
        ] {
            assert_ne!(read(own), read(&renamed(other, &table)), "{other}");
        }
    }
}
