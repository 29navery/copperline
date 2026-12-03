use rhai::{Engine, ImmutableString, Scope};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
pub struct EditorState {
    pub text: String,
    pub selection: (usize, usize),
    pub language: String,
    pub filename: String,
    pub has_editor: bool,
}

pub struct Effects {
    pub state: EditorState,
    pub changed: bool,
    pub select: bool,
    pub notice: Option<String>,
    pub clipboard: Option<String>,
    pub search: Option<String>,
    pub actions: Vec<String>,
    error: Option<String>,
}

pub fn run(script: &str, state: EditorState) -> Result<Effects, String> {
    let effects = Rc::new(RefCell::new(Effects {
        state,
        changed: false,
        select: false,
        notice: None,
        clipboard: None,
        search: None,
        actions: Vec::new(),
        error: None,
    }));
    let mut engine = Engine::new();
    engine
        .set_max_operations(80_000)
        .set_max_expr_depths(60, 24)
        .set_max_call_levels(24)
        .set_max_string_size(2 * 1024 * 1024)
        .set_max_array_size(8192)
        .set_max_map_size(1024)
        .disable_symbol("import")
        .disable_symbol("eval");
    engine.on_print(|_| {});
    engine.on_debug(|_, _, _| {});

    let read = effects.clone();
    engine.register_fn("document_text", move || read.borrow().state.text.clone());
    let read = effects.clone();
    engine.register_fn("selected_text", move || {
        let effects = read.borrow();
        let (start, end) = byte_range(&effects.state);
        effects.state.text[start..end].to_owned()
    });
    let read = effects.clone();
    engine.register_fn("selection_start", move || {
        read.borrow().state.selection.0 as i64
    });
    let read = effects.clone();
    engine.register_fn("selection_end", move || {
        read.borrow().state.selection.1 as i64
    });

    let write = effects.clone();
    engine.register_fn("replace_selection", move |text: ImmutableString| {
        let mut effects = write.borrow_mut();
        if !require_editor(&mut effects) {
            return;
        }
        let (start, end) = byte_range(&effects.state);
        if effects.state.text.len() - (end - start) + text.len() > 2 * 1024 * 1024 {
            effects.error = Some("The resulting document exceeds 2 MiB.".into());
            return;
        }
        effects.state.text.replace_range(start..end, text.as_str());
        let caret = effects.state.selection.0 + text.chars().count();
        effects.state.selection = (caret, caret);
        effects.changed = true;
    });
    let write = effects.clone();
    engine.register_fn("set_document", move |text: ImmutableString| {
        let mut effects = write.borrow_mut();
        if !require_editor(&mut effects) {
            return;
        }
        effects.state.text = text.into_owned();
        effects.state.selection = (0, 0);
        effects.changed = true;
    });
    let write = effects.clone();
    engine.register_fn("set_selection", move |first: i64, last: i64| {
        let mut effects = write.borrow_mut();
        if !require_editor(&mut effects) {
            return;
        }
        let length = effects.state.text.chars().count() as i64;
        if first < 0 || first > last || last > length {
            effects.error = Some("The extension supplied an invalid selection.".into());
            return;
        }
        effects.state.selection = (first as usize, last as usize);
        effects.select = true;
    });

    let out = effects.clone();
    engine.register_fn("notify", move |message: ImmutableString| {
        out.borrow_mut().notice = Some(message.chars().take(400).collect())
    });
    let out = effects.clone();
    engine.register_fn("copy_text", move |text: ImmutableString| {
        out.borrow_mut().clipboard = Some(text.into_owned())
    });
    let out = effects.clone();
    engine.register_fn("search_workspace", move |query: ImmutableString| {
        out.borrow_mut().search = Some(query.chars().take(240).collect())
    });
    let out = effects.clone();
    engine.register_fn("run_action", move |command: ImmutableString| {
        let mut effects = out.borrow_mut();
        if effects.actions.len() >= 12 || crate::extension_action(command.as_str()).is_none() {
            effects.error = Some(format!("Unavailable Copperline action: {command}"));
        } else {
            effects.actions.push(command.into_owned());
        }
    });

    let mut scope = Scope::new();
    {
        let effects = effects.borrow();
        scope
            .push_constant("language", effects.state.language.clone())
            .push_constant("filename", effects.state.filename.clone())
            .push_constant("has_editor", effects.state.has_editor);
    }
    let _: rhai::Dynamic = engine
        .eval_with_scope(&mut scope, script)
        .map_err(|error| error.to_string())?;
    drop(engine);
    let effects = Rc::into_inner(effects).unwrap().into_inner();
    if let Some(error) = effects.error.as_ref() {
        return Err(error.clone());
    }
    Ok(effects)
}

fn require_editor(effects: &mut Effects) -> bool {
    if effects.state.has_editor {
        return true;
    }
    effects.error = Some("Open a document before running this extension command.".into());
    false
}

fn byte_range(state: &EditorState) -> (usize, usize) {
    (
        crate::language::byte_at(&state.text, state.selection.0),
        crate::language::byte_at(&state.text, state.selection.1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_edits_unicode_selection_and_returns_actions_together() {
        let state = EditorState {
            text: "aλc".into(),
            selection: (1, 2),
            has_editor: true,
            ..EditorState::default()
        };
        let output = run(
            r#"let old = selected_text(); replace_selection("[" + old + "]"); notify("done");"#,
            state,
        )
        .unwrap();
        assert_eq!(output.state.text, "a[λ]c");
        assert_eq!(output.state.selection, (4, 4));
        assert_eq!(output.notice.as_deref(), Some("done"));
    }

    #[test]
    fn invalid_or_nonterminating_commands_do_not_return_effects() {
        assert!(run("while true {}", EditorState::default()).is_err());
        assert!(run(r#"import "external" as file;"#, EditorState::default()).is_err());
        assert!(run(r#"replace_selection("text");"#, EditorState::default()).is_err());
    }
}
