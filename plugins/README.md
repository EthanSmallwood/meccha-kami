# meccha kami plugins

Drop-in plugins for [meccha kami](../README.md). These packages require meccha kami 0.2.0 or later with folder plugin API v1.

## Install a plugin

1. Download or clone this repository.
2. In meccha kami, choose **Plugins → Open plugins folder**.
3. Copy the individual plugin folder into that location. For example, put `markdown-colours/plugin.toml` inside the plugins folder. Each plugin needs its own subfolder.
4. Choose **Reload plugins** and **Enable**. You can disable a plugin without removing its folder.

**Markdown Colours** highlights syntax in both themes. **Edit Preview** opens a draft editor from supported preview blocks and table cells. Choose **Apply to draft** to update the live Markdown and **Save** to write it to disk. Users who subscribed to these plugins in an earlier version keep those preferences when the matching folders are installed.

## Write a plugin

Create a folder with a UTF-8 `plugin.toml`. Use a stable, unique ID containing lowercase ASCII letters, numbers, hyphens or dot-separated segments. The manifest identifies the plugin and declares contributions. Author names and versions are shown in the Plugins dialog.

```toml
id = "example.checklist"
name = "Checklist"
author = "Your name"
version = "1.0.0"
api_version = 1

[[commands]]
id = "insert-checklist"
title = "Insert checklist"
insert_markdown = "checklist.md"
```

Place `checklist.md` beside the manifest and reload. An enabled command in the Plugins dialog inserts Markdown at the source selection or cursor, or appends to the draft if the source editor has no saved cursor. The insertion is one undoable edit.

- A `[syntax]` contribution can style `heading`, `emphasis`, `link`, `code` and `marker`. Use `"link"`, `"muted"` or an RGB pair with separate light and dark values, as shown in Markdown Colours.
- A `[preview_edit]` contribution can configure a `block` label, `table_cell` label, optional `hint` and one or more of `double_click`, `context_menu` and `enter`. Omit a label to leave that target uneditable.
- If multiple enabled plugins supply the same syntax or preview capability, the first plugin ID in alphabetical order supplies it. Insert commands from all enabled plugins are available.

API v1 uses declarative packages. The host supplies Markdown parsing, preview rendering and the operations that safely apply edits to the shared draft.
