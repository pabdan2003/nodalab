//! Compact schematic controls, independent of the document and PCB editors.
use super::*;
use std::io::Read;

pub fn load(profile: Option<&Path>) -> bool {
    profile
        .and_then(|p| std::fs::File::open(p.join("schematic-ui.json")).ok())
        .and_then(|file| serde_json::from_reader::<_, Value>(file.take(1024)).ok())
        .is_some_and(|value| value["touch_mode"] == true)
}

impl App {
    pub(super) fn set_touch_mode(&mut self, enabled: bool, profile: Option<&Path>) {
        self.touch_mode = enabled;
        if !enabled && self.tool == Tool::Pan {
            self.tool = Tool::Select;
            self.anchor = None;
        }
        if let Some(root) = profile {
            let result = std::fs::create_dir_all(root)
                .map_err(|error| error.to_string())
                .and_then(|()| {
                    document::atomic_write(
                        &root.join("schematic-ui.json"),
                        if enabled {
                            b"{\"touch_mode\":true}"
                        } else {
                            b"{\"touch_mode\":false}"
                        },
                    )
                });
            if let Err(error) = result {
                self.fail(error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touch_preference_is_independent_of_circuit_undo_and_leaving_pan() {
        let folder = tempfile::tempdir().unwrap();
        let profile = Some(folder.path());
        let mut app = App::new();
        app.home = false;
        let original = app.doc.clone();
        assert!(!load(profile));
        app.set_touch_mode(true, profile);
        assert!(load(profile));
        assert!(!app.touch_inspector);
        let _ = app.update(Msg::TouchInspector);
        assert!(app.touch_inspector);
        let _ = app.update(Msg::Tool(Tool::Pan));
        assert_eq!(app.tool, Tool::Pan);
        app.set_touch_mode(false, profile);
        assert!(!load(profile));
        assert_eq!(app.tool, Tool::Select);
        assert_eq!(app.doc, original);
        assert!(app.undo.is_empty());
    }
}

#[cfg(test)]
#[test]
fn snap_toggle_stays_on_current_sheet_without_refitting_or_showing_paper() {
    let mut a = App::new();
    a.home = false;
    let _ = a.update(Msg::AddSheet);
    a.edit()["paper_visible"] = json!(false);
    let center = a.viewport.center;
    let zoom = a.viewport.zoom;
    let _ = a.update(Msg::SnapGrid);
    assert_eq!(a.sheet()["snap_enabled"], false);
    assert_eq!(a.sheet()["paper_visible"], false);
    assert_eq!(a.viewport.center, center);
    assert_eq!(a.viewport.zoom, zoom);
    assert_ne!(sheet(&a.doc, 0)["snap_enabled"], false);
    let _ = a.update(Msg::Undo);
    assert_ne!(a.sheet()["snap_enabled"], false);
}
