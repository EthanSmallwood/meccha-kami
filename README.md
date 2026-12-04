# meccha kami / めっちゃ紙

**meccha kami** is a Rust desktop editor for local Markdown files. Use **File → Open folder** to browse a collection or **File → Open file** to work on a single Markdown document. The executable also accepts a folder or Markdown file as its first argument. On Windows, an optional `startup-folder` file in `%LOCALAPPDATA%\meccha kami` supplies the first workspace before any Quick Resume history exists.

## Install on Windows

Run `meccha-kami-setup.exe` on 64-bit Windows. Setup installs to `%LOCALAPPDATA%\Programs\meccha kami` for the current user without administrator rights and adds **meccha kami** to the Start menu. Close the app before running Setup again to update it. To remove it, use **Settings → Apps → Installed apps**. Uninstalling preserves your Markdown files and settings.

## Using the editor

- **File → Close folder** or **Close file** (Ctrl+W) goes to **Quick Resume**. Recent files and folders are saved locally. Reopening a folder restores its last selected page.
- The **File** menu prompts to save or discard pending edits when closing or switching workspaces. Cancel to keep editing.

- Pick a page in the sidebar and type in **Markdown**. The **Live preview** updates as you type.
- **Hide pages** gives the editor and preview more room. **Show pages** restores the page list and its filter.
- Choose **Light mode** or **Dark mode** in the toolbar. Both pop-out windows follow the selected theme, and the app remembers it when reopened.
- Drag the divider to resize the split or double-click it to centre the panes. Click the **⇄** button in the top toolbar to swap the editor and preview. **Pop out** moves either pane to its own Windows window. **Dock**, or closing the detached window, returns it to the main window.
- **Plugins** loads packages from individual folders under `%LOCALAPPDATA%\meccha kami\plugins`. Get **Markdown Colours** and **Edit Preview** from the [plugins folder](plugins/). Choose **Open plugins folder**, copy in the individual plugin folders, then choose **Reload plugins** and **Enable**.
- Select text in the editor, or double-click a word, to open the formatting menu. Underline, highlight and colour use inline HTML in the saved Markdown.
- With **Edit Preview** enabled, double-click a block or table cell in the preview. Choose **Apply to draft** to update the shared Markdown.
- Use the **Undo** and **Redo** arrows in the Markdown pane. Each arrow greys out when it has no edits available in that direction. Right-click an enabled arrow to jump through recent edits.
- **Ctrl+S** saves the active page. If you switch pages with unsaved changes, the app keeps each draft in memory and marks it in the sidebar.
- The preview opens local wiki page links and uses bundled images from Gitea wiki exports. Mermaid source remains editable as a Markdown code block.
- Tables in the preview have a distinct header, cell borders, wrapped text and column alignment. Wide tables scroll horizontally.
- In the Markdown pane, supported tables appear as editable grids. Double-click a cell to edit its Markdown. Right-click a cell to select, copy, clear, insert or delete rows and columns. Table edits update the draft and can be undone. Toggle **Raw Markdown** to work directly with the table source.
- Saving writes to the local Markdown file. Publishing to Gitea is separate.

## Building

Install stable Rust with the Windows MSVC toolchain and the Microsoft C++ Build Tools, or use the Windows GNU toolchain with MinGW binutils on PATH.

```powershell
cargo build --release --locked
cargo test --locked
```

The release binary is `target/release/meccha-kami.exe`. Windows builds embed the application icon.

### Build the Windows installer

After building the Windows x64 release, install [NSIS 3](https://nsis.sourceforge.io/Download) and run this from the repository root. Add the NSIS installation folder to `PATH` or invoke `makensis.exe` by its full path.

```powershell
makensis /WX installer\meccha-kami.nsi
```

Setup is written to `meccha-kami-setup.exe` in the repository root. If the release executable lives in a custom Cargo target directory, pass `/DAPP_EXE=C:\path\to\meccha-kami.exe` before the `.nsi` path.

## Settings and font license

Starting in v0.1.1, preferences and Quick Resume history are stored in `%LOCALAPPDATA%\meccha kami`. The first launch after upgrading imports theme, plugin subscriptions, Quick Resume history and startup settings from the old `%LOCALAPPDATA%\Margin` folder. Existing settings in `meccha kami` take precedence. The old folder is kept as a backup.

The Japanese wordmark uses a renamed five-glyph subset of Noto Sans JP under the [SIL Open Font License](assets/noto-sans-jp-OFL.txt).
