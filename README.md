# Margin

Margin is a Rust desktop editor for local Markdown files. Use **Open folder** or **Ctrl+O** to browse a folder of Markdown pages. The executable also accepts a folder or Markdown file as its first argument. On Windows, an optional `startup-folder` file in `%LOCALAPPDATA%\Margin` can contain a default folder path.

- Pick a page in the sidebar and type in **Markdown**. The **Live preview** updates as you type.
- **Hide pages** gives the editor and preview more room. **Show pages** restores the page list and its filter.
- Choose **Light mode** or **Dark mode** in the toolbar. Both pop-out windows follow the selected theme, and Margin remembers it when reopened.
- Drag the divider to resize the split. Click the **⇄** button in the top toolbar to swap the editor and preview. **Pop out** moves either pane to its own Windows window. **Dock**, or closing the detached window, returns it to the main window.
- **Plugins** lets you subscribe to **Markdown Colours** to highlight the source as you type. Use **Unsubscribe** to turn it off. The subscription is a local preference.
- Select text in the editor, or double-click a word, to open the formatting menu. Underline, highlight and colour use inline HTML in the saved Markdown.
- Subscribe to **Edit Preview** under **Plugins**, then double-click a block or table cell in the preview. Choose **Apply to draft** to update the shared Markdown.
- **Ctrl+S** saves the active page. If you switch pages with unsaved changes, Margin keeps each draft in memory and marks it in the sidebar.
- The preview opens local wiki page links and uses bundled images from Gitea wiki exports. Mermaid source remains editable as a Markdown code block.
- Tables in the preview have a distinct header, cell borders, wrapped text and column alignment. Wide tables scroll horizontally.
- Saving writes to the local Markdown file. Publishing to Gitea is separate.

## Building

Install stable Rust with the Windows MSVC toolchain and the Microsoft C++ Build Tools, or use the Windows GNU toolchain with MinGW binutils on PATH.

```powershell
cargo build --release --locked
cargo test --locked
```

The release binary is `target/release/margin.exe`.
