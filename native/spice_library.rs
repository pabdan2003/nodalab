use std::fmt;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub type Line = (String, String);

pub(crate) const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_DEPTH: usize = 32;

/// Tell the importer which failures a user-selected folder could resolve.
#[derive(Debug)]
pub struct DeckError {
    message: String,
    needs_library_root: bool,
}
impl DeckError {
    pub fn needs_library_root(&self) -> bool {
        self.needs_library_root
    }
    fn context(self, context: impl fmt::Display) -> Self {
        Self {
            message: format!("{context}: {}", self.message),
            ..self
        }
    }
    fn outside(filename: &str) -> Self {
        Self {
            message: format!(
                "SPICE library is outside the selected deck's folder and authorized library folder: {filename}"
            ),
            needs_library_root: true,
        }
    }
}
impl From<String> for DeckError {
    fn from(message: String) -> Self {
        Self {
            message,
            needs_library_root: false,
        }
    }
}
impl From<&str> for DeckError {
    fn from(message: &str) -> Self {
        message.to_string().into()
    }
}
impl fmt::Display for DeckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for DeckError {}

pub fn read_deck(
    text: &str,
    source: Option<&Path>,
    warnings: &mut Vec<String>,
) -> Result<Vec<Line>, String> {
    read_with_roots(text, source, warnings, vec![]).map_err(|error| error.to_string())
}

fn canonical_directory(path: &Path) -> Result<PathBuf, DeckError> {
    let root = fs::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !root.is_dir() {
        return Err(format!("{}: expected a SPICE library folder", path.display()).into());
    }
    Ok(root)
}

// Desktop imports allow the deck directory and, for one import only, an
// explicit library directory. Paths resolve from the including file, not by
// searching the approved directories for a matching basename.
pub(crate) fn read_portable_deck(
    text: &str,
    source: Option<&Path>,
    warnings: &mut Vec<String>,
    library_root: Option<&Path>,
) -> Result<Vec<Line>, DeckError> {
    let mut roots = Vec::new();
    if let Some(path) = source {
        roots.push(canonical_directory(
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new(".")),
        )?);
    }
    if let Some(root) = library_root {
        if roots.is_empty() {
            return Err("library resolution requires a source file".into());
        }
        let root = canonical_directory(root)?;
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    read_with_roots(text, source, warnings, roots)
}

fn read_with_roots(
    text: &str,
    source: Option<&Path>,
    warnings: &mut Vec<String>,
    roots: Vec<PathBuf>,
) -> Result<Vec<Line>, DeckError> {
    let mut reader = Reader {
        stack: Vec::new(),
        bytes_left: MAX_BYTES,
        warnings,
        roots,
    };
    if text.len() > MAX_BYTES {
        return Err("SPICE input exceeds 32 MiB.".into());
    }
    reader.bytes_left -= text.len();
    if let Some(path) = source {
        reader.stack.push((
            fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
            None,
        ));
    }
    let mut output = Vec::new();
    reader.expand(text, source, true, None, &mut output)?;
    Ok(output)
}

fn statement(line: &str) -> (&str, &str) {
    line.split_once(char::is_whitespace)
        .map_or((line, ""), |(head, body)| (head, body.trim()))
}

// These two dialect markers are accepted only as standalone tokens. Treating
// every '$' or '//' as a comment would alter literal node names and paths.
fn separated_comment(line: &str, at: usize) -> bool {
    let (before, after) = line.split_at(at);
    if !before.is_empty() && !before.ends_with(char::is_whitespace) {
        return false;
    }
    after
        .strip_prefix('$')
        .or_else(|| after.strip_prefix("//"))
        .is_some_and(|tail| tail.is_empty() || tail.starts_with(char::is_whitespace))
}

fn logical_lines(text: &str, source: Option<&Path>, warnings: &mut Vec<String>) -> Vec<Line> {
    let mut logical: Vec<Line> = Vec::new();
    let mut control = 0usize;
    for (index, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let mut quote = None;
        let mut braces = 0usize;
        let end = raw.char_indices().find_map(|(i, ch)| match (quote, ch) {
            (Some(active), c) if active == c => {
                quote = None;
                None
            }
            (None, '\'' | '"') => {
                quote = Some(ch);
                None
            }
            (None, ';') => Some(i),
            (None, '{') => {
                braces = braces.saturating_add(1);
                None
            }
            (None, '}') => {
                braces = braces.saturating_sub(1);
                None
            }
            (None, '$' | '/') if braces == 0 && separated_comment(raw, i) => Some(i),
            _ => None,
        });
        let line = raw[..end.unwrap_or(raw.len())].trim();
        if line.is_empty() || line.starts_with('*') {
            continue;
        }
        let number = index + 1;
        let location = source.map_or_else(
            || format!("Line {number}"),
            |path| format!("{}:{number}", path.display()),
        );
        let keyword = statement(line).0.to_ascii_lowercase();
        match keyword.as_str() {
            ".control" => {
                control += 1;
                continue;
            }
            ".endc" => {
                control = control.saturating_sub(1);
                continue;
            }
            _ if control != 0 => continue,
            _ => {}
        }
        if let Some(continuation) = line.strip_prefix('+') {
            if let Some((_, previous)) = logical.last_mut() {
                previous.push(' ');
                previous.push_str(continuation.trim());
            } else {
                warnings.push(format!("{location}: unexpected continuation"));
            }
        } else {
            logical.push((location, line.to_string()));
        }
    }
    logical
}

fn arguments(mut text: &str) -> Result<Vec<&str>, &'static str> {
    let mut fields = Vec::new();
    while !text.is_empty() {
        let (word, rest) = if let Some(quote @ ('\'' | '"')) = text.chars().next() {
            let (word, rest) = text[1..].split_once(quote).ok_or("unclosed library path")?;
            if rest.starts_with(|ch: char| !ch.is_whitespace()) {
                return Err("expected a space after quoted library path");
            }
            (word, rest)
        } else {
            statement(text)
        };
        fields.push(word);
        text = rest.trim_start();
    }
    Ok(fields)
}

struct Reader<'a> {
    stack: Vec<(PathBuf, Option<String>)>,
    bytes_left: usize,
    warnings: &'a mut Vec<String>,
    roots: Vec<PathBuf>,
}

impl Reader<'_> {
    fn expand(
        &mut self,
        text: &str,
        path: Option<&Path>,
        root: bool,
        section: Option<&str>,
        output: &mut Vec<Line>,
    ) -> Result<(), DeckError> {
        let lines = logical_lines(text, if root { None } else { path }, self.warnings);
        let mut active_section: Option<String> = None;
        let mut section_seen = false;
        let has_sections = section.is_some()
            || lines
                .iter()
                .any(|(_, line)| statement(line).0.eq_ignore_ascii_case(".endl"));
        for (location, line) in lines {
            let (head, body) = statement(&line);
            let keyword = head.to_ascii_lowercase();
            if has_sections && keyword == ".lib" && active_section.is_none() {
                if let [name] = arguments(body)
                    .map_err(|reason| format!("{location}: {reason}"))?
                    .as_slice()
                {
                    let name = name.to_ascii_lowercase();
                    if Some(name.as_str()) == section {
                        if section_seen {
                            return Err(format!("{location}: duplicate .LIB section {name}").into());
                        }
                        section_seen = true;
                    }
                    active_section = Some(name);
                    continue;
                }
            }
            if keyword == ".endl" {
                let name = active_section
                    .take()
                    .ok_or_else(|| format!("{location}: unmatched .ENDL"))?;
                if !body.is_empty() && !body.eq_ignore_ascii_case(&name) {
                    return Err(format!("{location}: .ENDL does not match .LIB {name}").into());
                }
                continue;
            }
            if section.is_some() {
                if active_section.as_deref() != section {
                    continue;
                }
            } else if active_section.is_some() {
                continue;
            }
            if !self.roots.is_empty()
                && matches!(keyword.as_str(), ".if" | ".elseif" | ".else" | ".endif")
            {
                return Err(
                    format!("{location}: conditional SPICE statements are not supported").into(),
                );
            }
            match keyword.as_str() {
                ".end" => break,
                ".include" | ".inc" | ".lib" => {
                    let fields =
                        arguments(body).map_err(|reason| format!("{location}: {reason}"))?;
                    let (file, selection) = match (keyword.as_str(), fields.as_slice()) {
                        (_, [file]) if !file.is_empty() => (*file, None),
                        (".lib", [file, section]) if !file.is_empty() && !section.is_empty() => {
                            (*file, Some(section.to_ascii_lowercase()))
                        }
                        _ => return Err(format!("{location}: invalid {head} directive").into()),
                    };
                    self.load(path, file, selection, output)
                        .map_err(|error| error.context(&location))?;
                }
                _ => output.push((location, line)),
            }
        }
        if let Some(name) = active_section {
            return Err(format!("missing .ENDL for section {name}").into());
        }
        if let Some(section) = section.filter(|_| !section_seen) {
            return Err(format!("missing .LIB section {section}").into());
        }
        Ok(())
    }

    fn load(
        &mut self,
        from: Option<&Path>,
        filename: &str,
        section: Option<String>,
        output: &mut Vec<Line>,
    ) -> Result<(), DeckError> {
        let directory = from
            .and_then(Path::parent)
            .ok_or("library resolution requires a source file")?;
        let path = if self.roots.is_empty() {
            // Leave the legacy Qt ABI's resolution policy alone.
            let requested = directory.join(filename);
            fs::canonicalize(&requested)
                .map_err(|error| format!("{}: {error}", requested.display()))?
        } else {
            let portable = filename.replace('\\', "/");
            if portable.starts_with('/') || portable.as_bytes().get(1) == Some(&b':') {
                return Err(format!("Use a relative SPICE library path: {filename}").into());
            }
            // Nested locations are canonical; the top-level directory was
            // canonicalized once when selecting the deck. Check lexical fit
            // before probing an unapproved location, then canonical fit so a
            // symlink cannot bypass either allowed directory.
            let directory = if directory.is_absolute() && self.stack.len() > 1 {
                directory
            } else {
                self.roots[0].as_path()
            };
            let portable = Path::new(&portable);
            let mut normalized = directory.to_path_buf();
            for part in portable.components() {
                match part {
                    Component::Normal(part) => normalized.push(part),
                    Component::ParentDir => {
                        normalized.pop();
                    }
                    Component::CurDir => {}
                    _ => {
                        return Err(format!("Use a relative SPICE library path: {filename}").into());
                    }
                }
            }
            let inside = |path: &Path| self.roots.iter().any(|root| path.starts_with(root));
            if !inside(&normalized) {
                return Err(DeckError::outside(filename));
            }
            let requested = directory.join(portable);
            let resolved = fs::canonicalize(&requested)
                .map_err(|error| format!("{}: {error}", requested.display()))?;
            if !inside(&resolved) {
                return Err(DeckError::outside(filename));
            }
            resolved
        };
        let key = (path, section);
        if self.stack.contains(&key) {
            return Err(format!("recursive SPICE library reference to {}", key.0.display()).into());
        }
        if self.stack.len() >= MAX_DEPTH {
            return Err("SPICE library nesting exceeds 32 levels".into());
        }
        let metadata = fs::metadata(&key.0).map_err(|error| error.to_string())?;
        if !metadata.is_file() || metadata.len() > self.bytes_left as u64 {
            return Err(format!(
                "{}: expected a regular SPICE file within the 32 MiB import limit",
                key.0.display()
            )
            .into());
        }
        let file = File::open(&key.0).map_err(|error| format!("{}: {error}", key.0.display()))?;
        let mut bytes = Vec::new();
        file.take(self.bytes_left as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("{}: {error}", key.0.display()))?;
        self.bytes_left = self
            .bytes_left
            .checked_sub(bytes.len())
            .ok_or("SPICE library import exceeds 32 MiB")?;
        let text = String::from_utf8_lossy(&bytes);
        self.stack.push(key.clone());
        let result = self.expand(&text, Some(&key.0), false, key.1.as_deref(), output);
        self.stack.pop();
        result.map_err(|error| error.context(key.0.display()))
    }
}
