use eframe::egui::{
    self, Context, Id, RichText, TextEdit, Ui, text::CCursorRange, util::undoer::Undoer,
};

const MAX_VISIBLE_STEPS: usize = 12;

#[derive(Clone, Copy)]
enum Direction {
    Undo,
    Redo,
}

impl Direction {
    fn label(self) -> &'static str {
        match self {
            Self::Undo => "Undo",
            Self::Redo => "Redo",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Undo => "\u{21b6}",
            Self::Redo => "\u{21b7}",
        }
    }

    fn shortcut(self) -> &'static str {
        match self {
            Self::Undo => "Ctrl+Z",
            Self::Redo => "Ctrl+Y",
        }
    }
}

type Snapshot = (CCursorRange, String);
type TextEditUndoer = Undoer<Snapshot>;

#[derive(Clone, Copy, Default)]
struct Availability {
    undo: bool,
    redo: bool,
}

#[derive(Clone)]
struct CachedAvailability {
    editor_id: Id,
    snapshot: Snapshot,
    buttons: Availability,
    refresh_at: f64,
}

fn availability(ctx: &Context, editor_id: Id, text: &str) -> Availability {
    let cache_id = Id::new("edit-history-availability");
    let Some(state) = TextEdit::load_state(ctx, editor_id) else {
        ctx.data_mut(|data| data.remove::<CachedAvailability>(cache_id));
        return Availability::default();
    };
    let cursor = state.cursor.char_range().unwrap_or_default();
    let now = ctx.input(|input| input.time);
    let cached = ctx.data_mut(|data| {
        let cache = data.get_temp_mut_or_insert_with(cache_id, || CachedAvailability {
            editor_id,
            snapshot: (cursor, String::new()),
            buttons: Availability::default(),
            refresh_at: f64::NEG_INFINITY,
        });
        (cache.editor_id == editor_id
            && cache.snapshot.0 == cursor
            && cache.snapshot.1 == text
            && now < cache.refresh_at)
            .then_some(cache.buttons)
    });
    if let Some(buttons) = cached {
        return buttons;
    }

    // Egui's undoer owns document snapshots. Inspect it when the edit changes,
    // and occasionally after typing settles, instead of cloning it every frame.
    let mut snapshot = (cursor, text.to_owned());
    let mut undoer = state.undoer();
    let redo = undoer.has_redo(&snapshot)
        && step(&mut undoer.clone(), &mut snapshot.clone(), Direction::Redo).is_some();
    let undo = step(&mut undoer, &mut snapshot, Direction::Undo).is_some();
    let buttons = Availability { undo, redo };
    ctx.data_mut(|data| {
        data.insert_temp(
            cache_id,
            CachedAvailability {
                editor_id,
                snapshot: (cursor, text.to_owned()),
                buttons,
                refresh_at: now + 1.0,
            },
        )
    });
    buttons
}

pub fn controls(ui: &mut Ui, editor_id: Id, text: &mut String) -> bool {
    let enabled = availability(ui.ctx(), editor_id, text);
    let mut changed = false;
    for (direction, available) in [
        (Direction::Undo, enabled.undo),
        (Direction::Redo, enabled.redo),
    ] {
        let button = ui
            .add_enabled(
                available,
                egui::Button::new(RichText::new(direction.icon()).monospace().size(16.0)),
            )
            .on_hover_text(format!(
                "{} ({}) · Right-click for history",
                direction.label(),
                direction.shortcut()
            ))
            .on_disabled_hover_text(format!("Nothing to {}", direction.label().to_lowercase()));
        button.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                button.enabled(),
                direction.label(),
            )
        });

        let mut steps = button.clicked().then_some(1);
        button.context_menu(|ui| {
            ui.label(RichText::new(format!("{} history", direction.label())).strong());
            let labels = history_labels(ui.ctx(), editor_id, text, direction);
            if labels.is_empty() {
                ui.label(format!("No edits to {}.", direction.label().to_lowercase()));
            }
            for (index, description) in labels.iter().enumerate() {
                let step = index + 1;
                let button = format!("{step} · {description}");
                if ui.button(button).clicked() {
                    steps = Some(step);
                    ui.close();
                }
            }
        });
        if let Some(steps) = steps {
            changed |= jump(ui.ctx(), editor_id, text, direction, steps);
        }
    }
    changed
}

pub fn shortcuts(ctx: &Context, editor_id: Id, text: &mut String) -> bool {
    let direction = ctx.input_mut(|input| {
        use egui::{Key, Modifiers};
        if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
            || input.consume_key(Modifiers::COMMAND, Key::Y)
        {
            Some(Direction::Redo)
        } else if input.consume_key(Modifiers::COMMAND, Key::Z) {
            Some(Direction::Undo)
        } else {
            None
        }
    });
    direction.is_some_and(|direction| jump(ctx, editor_id, text, direction, 1))
}

fn current_state(cursors: Option<CCursorRange>, text: &str) -> Snapshot {
    (cursors.unwrap_or_default(), text.to_owned())
}

fn step(
    history: &mut TextEditUndoer,
    current: &mut Snapshot,
    direction: Direction,
) -> Option<String> {
    loop {
        let next = match direction {
            Direction::Undo => history.undo(current),
            Direction::Redo => history.redo(current),
        }?;
        let changed = current.1 != next.1;
        if changed {
            let previous = std::mem::replace(current, next.clone());
            return Some(previous.1);
        }
        current.clone_from(next);
    }
}

fn history_labels(ctx: &Context, editor_id: Id, text: &str, direction: Direction) -> Vec<String> {
    let Some(state) = TextEdit::load_state(ctx, editor_id) else {
        return Vec::new();
    };
    let mut history = state.undoer();
    let mut current = current_state(state.cursor.char_range(), text);
    (0..MAX_VISIBLE_STEPS)
        .map_while(|_| {
            let prior = step(&mut history, &mut current, direction)?;
            let description = match direction {
                Direction::Undo => describe_change(&current.1, &prior),
                Direction::Redo => describe_change(&prior, &current.1),
            };
            Some(description)
        })
        .collect()
}

fn jump(
    ctx: &Context,
    editor_id: Id,
    text: &mut String,
    direction: Direction,
    count: usize,
) -> bool {
    let Some(mut state) = TextEdit::load_state(ctx, editor_id) else {
        return false;
    };
    let mut current = current_state(state.cursor.char_range(), text);
    let mut history = state.undoer();
    for _ in 0..count {
        if step(&mut history, &mut current, direction).is_none() {
            return false;
        }
    }

    let (selection, replacement) = current;
    *text = replacement;
    state.cursor.set_char_range(Some(selection));
    state.set_undoer(history);
    TextEdit::store_state(ctx, editor_id, state);
    ctx.memory_mut(|memory| memory.request_focus(editor_id));
    true
}

fn describe_change(before: &str, after: &str) -> String {
    let common: usize = before
        .chars()
        .zip(after.chars())
        .take_while(|(a, b)| a == b)
        .map(|(character, _)| character.len_utf8())
        .sum();
    let before = &before[common..];
    let after = &after[common..];
    let suffix: usize = before
        .chars()
        .rev()
        .zip(after.chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(character, _)| character.len_utf8())
        .sum();
    let removed = &before[..before.len() - suffix];
    let added = &after[..after.len() - suffix];
    if removed.is_empty() {
        format!("Added {}", snippet(added))
    } else if added.is_empty() {
        format!("Removed {}", snippet(removed))
    } else {
        format!("Changed {} to {}", snippet(removed), snippet(added))
    }
}

fn snippet(text: &str) -> String {
    let condensed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if condensed.is_empty() {
        return "whitespace".to_owned();
    }
    let mut characters = condensed.chars();
    let preview = characters.by_ref().take(30).collect::<String>();
    let ellipsis = if characters.next().is_some() {
        "…"
    } else {
        ""
    };
    format!("‘{preview}{ellipsis}’")
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::text::CCursor;

    #[test]
    fn jumping_undoes_text_steps_and_keeps_the_redo_chain() {
        let cursor = |position| CCursorRange::one(CCursor::new(position));
        let make = |position, text: &str| (cursor(position), text.to_owned());
        let mut undoer = TextEditUndoer::default();
        for snapshot in [
            make(0, "Start"),
            make(1, "Start"),
            make(7, "Start α"),
            make(8, "Start α"),
            make(9, "Start αβ"),
        ] {
            undoer.add_undo(&snapshot);
        }
        let mut state = make(9, "Start αβ");
        assert_eq!(
            step(&mut undoer, &mut state, Direction::Undo).as_deref(),
            Some("Start αβ")
        );
        assert_eq!(state.1, "Start α");
        assert_eq!(
            step(&mut undoer, &mut state, Direction::Undo).as_deref(),
            Some("Start α")
        );
        assert_eq!(state.1, "Start");
        step(&mut undoer, &mut state, Direction::Redo).unwrap();
        step(&mut undoer, &mut state, Direction::Redo).unwrap();
        assert_eq!(state.1, "Start αβ");
        assert_eq!(describe_change("Aü", "A雪"), "Changed ‘ü’ to ‘雪’");
    }
}
