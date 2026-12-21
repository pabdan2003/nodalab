//! Read SPICE through the same bounded deck parser used by the Qt frontend.
use crate::{
    spice_expression::{Error, Parameters},
    spice_library::{Line, MAX_BYTES, read_portable_deck},
    spice_subckt::{Assignments, expand, split_assignments},
};
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};

pub use crate::spice_library::DeckError;

pub struct Deck {
    pub lines: Vec<Line>,
    pub warnings: Vec<String>,
    variables: Parameters,
}
impl Deck {
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::open_scoped(path, None).map_err(|error| error.to_string())
    }

    /// Authorize one additional directory for this import only. Does not search
    /// for substitute files or retain the directory as an application setting.
    pub fn open_scoped(path: &Path, library_root: Option<&Path>) -> Result<Self, DeckError> {
        let metadata = fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if !metadata.is_file() || metadata.len() > MAX_BYTES as u64 {
            return Err("Expected a regular SPICE file within the 32 MiB import limit".into());
        }
        let mut data = Vec::new();
        File::open(path)
            .and_then(|f| f.take(MAX_BYTES as u64 + 1).read_to_end(&mut data))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if data.len() > MAX_BYTES {
            return Err("SPICE input exceeds 32 MiB.".into());
        }
        Self::read_scoped(&String::from_utf8_lossy(&data), Some(path), library_root)
    }

    pub fn read(text: &str, source: Option<&Path>) -> Result<Self, String> {
        Self::read_scoped(text, source, None).map_err(|error| error.to_string())
    }

    fn read_scoped(
        text: &str,
        source: Option<&Path>,
        library_root: Option<&Path>,
    ) -> Result<Self, DeckError> {
        let mut warnings = Vec::new();
        let lines = read_portable_deck(text, source, &mut warnings, library_root)?;
        let (lines, definitions) = expand(lines, &mut warnings);
        let mut variables = Parameters::new();
        for (name, expression) in definitions {
            variables.define(0, &name, &expression, 0);
        }
        Ok(Self {
            lines,
            warnings,
            variables,
        })
    }
    pub fn number(&mut self, expression: &str) -> Result<f64, String> {
        self.variables.value(expression, 0).map_err(|error| {
            let detail = match error {
                Error::Syntax => "invalid expression",
                Error::Unknown => "undefined parameter",
                Error::Depth => "cyclic or deeply nested expression",
                Error::NonFinite => "non-finite result",
            };
            format!("{detail}: {expression}")
        })
    }
}

/// Parse named properties with the same expression rules as .SUBCKT.
pub fn assignments(input: &str, commas: bool) -> Result<(&str, Assignments), &'static str> {
    split_assignments(input, commas)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Tree(PathBuf);
    impl Tree {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            loop {
                let path = std::env::temp_dir().join(format!(
                    "nodalab-spice-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed),
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("Could not create a synthetic SPICE fixture: {e}"),
                }
            }
        }
        fn put(&self, path: &str, body: &str) -> PathBuf {
            let file = self.0.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, body).unwrap();
            file
        }
    }
    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn refused(file: &Path, root: Option<&Path>, scope: bool, contains: &str) {
        let error = Deck::open_scoped(file, root)
            .err()
            .expect("expected refusal");
        assert_eq!(error.needs_library_root(), scope, "{error}");
        assert!(
            error.to_string().contains(contains),
            "{error} did not contain {contains}"
        );
    }

    #[test]
    fn selected_sibling_library_is_visible_only_for_this_import() {
        let files = Tree::new();
        let main = files.put(
            "project/main.cir",
            "External models\n.INCLUDE drive.inc\nXexample a 0 part ratio=2\n.end\n",
        );
        files.put(
            "project/drive.inc",
            ".LIB \"..\\models library\\corners\\value.lib\" typ\n",
        );
        files.put(
            "models library/corners/value.lib",
            ".LIB slow
.INCLUDE not_present
.ENDL slow
.LIB typ
.INC \"../default; values.inc\"
.SUBCKT part a b ratio=1
Rpart a b {base*ratio}
.ENDS
.ENDL typ
",
        );
        files.put("models library/default; values.inc", ".param base=3k\n");
        files.put("models library fake/corners/value.lib", ".param base=5k\n");
        refused(&main, None, true, "drive.inc:1");
        refused(
            &main,
            Some(&files.0.join("models library fake")),
            true,
            "outside the selected",
        );
        let approved = files.0.join("models library");
        let mut deck = Deck::open_scoped(&main, Some(&approved)).unwrap();
        assert!(deck.warnings.is_empty(), "{:?}", deck.warnings);
        assert_eq!(deck.number("base").unwrap(), 3000.);
        let circuit_line = deck.lines.iter().find(|(_, s)| s.starts_with('R')).unwrap();
        assert!(circuit_line.0.contains("value.lib"), "{circuit_line:?}");
        let rendered_value = circuit_line
            .1
            .split_ascii_whitespace()
            .last()
            .unwrap()
            .to_owned();
        assert_eq!(deck.number(&rendered_value).unwrap(), 6000.);
        refused(&main, None, true, "outside the selected");
        refused(
            &main,
            Some(&approved.join("corners/value.lib")),
            false,
            "expected a SPICE library folder",
        );
    }

    #[test]
    fn approval_does_not_implicitly_search_or_execute() {
        let files = Tree::new();
        files.put("models/ref.inc", ".param gain=2k\n");
        let root = files.0.join("models");
        let path = files.put("project/main.cir", ".inc ref.inc\n");
        refused(&path, Some(&root), false, "ref.inc");
        for absolute in [
            "/models/ref.inc",
            "C:/models/ref.inc",
            r"\\server\models\ref.inc",
        ] {
            fs::write(&path, format!(".inc \"{absolute}\"\n")).unwrap();
            refused(&path, Some(&root), false, "relative SPICE");
        }
        fs::write(
            &path,
            ".control\n.control\n.endc\n.inc ../outside.inc\n.endc\nV1 a 0 5\n",
        )
        .unwrap();
        let deck = Deck::open_scoped(&path, Some(&root)).unwrap();
        assert_eq!(deck.lines.len(), 1);
        assert_eq!(deck.lines[0].1, "V1 a 0 5");
        fs::write(&path, ".if 1\n.inc ../outside.inc\n.endif\n").unwrap();
        refused(&path, Some(&root), false, "conditional SPICE");
    }

    #[test]
    fn additional_folder_preserves_aggregate_size_and_recursion_limits() {
        let files = Tree::new();
        let path = files.put("project/main.cir", ".inc ../models/cycle.lib\n");
        files.put("models/cycle.lib", ".inc ../project/main.cir\n");
        let root = files.0.join("models");
        refused(&path, Some(&root), false, "recursive SPICE");
        let large = files.put("models/large.inc", "* only synthetic size metadata\n");
        File::options()
            .write(true)
            .open(large)
            .unwrap()
            .set_len(MAX_BYTES as u64)
            .unwrap();
        fs::write(&path, ".inc ../models/large.inc\n").unwrap();
        refused(&path, Some(&root), false, "32 MiB");
        for i in 0..32 {
            files.put(
                &format!("models/chain{i}.inc"),
                &format!(".inc chain{}.inc\n", i + 1),
            );
        }
        fs::write(&path, ".inc ../models/chain0.inc\n").unwrap();
        refused(&path, Some(&root), false, "32 levels");
    }

    #[cfg(unix)]
    #[test]
    fn approved_folder_still_does_not_follow_outside_links() {
        let files = Tree::new();
        let outside = files.put("unapproved/ref.inc", ".param model=4k\n");
        let approved = files.put("models/model.inc", ".inc link.inc\n");
        std::os::unix::fs::symlink(outside, approved.with_file_name("link.inc")).unwrap();
        let main = files.put("project/main.cir", ".inc ../models/model.inc\n");
        refused(&main, Some(&files.0.join("models")), true, "model.inc:1");
    }
}
