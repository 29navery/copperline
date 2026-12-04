# Copperline

<img src="assets/brand/icon.jpg" alt="Copperline app icon" width="96">

Copperline is a desktop code editor for Windows written in Rust. It opens local folders as workspaces and includes a dark theme, a resizable file explorer, and a ribbon that adapts to the window width.

## Features

- Search across a workspace, find files with Quick Open, and work in two editor panes.
- Get syntax highlighting, snippets, and built-in suggestions for common languages. Configure language servers for project-aware completion and go-to-definition.
- Preview HTML, CSS, and JavaScript with live reload, including unsaved changes in open tabs.
- Run PowerShell in the integrated terminal and keep multiple shell sessions open.
- Customize themes and keyboard shortcuts, import supported VSIX contributions, and install native Copperline extensions.

## Build and run on Windows

Install Rust with the MSVC toolchain and the **Desktop development with C++** workload from Visual Studio Build Tools. The embedded Live Preview uses the WebView2 runtime.

```powershell
git clone https://github.com/29navery/copperline.git
cd copperline
cargo run --locked --release
```

Cargo writes the executable to `target\release\copperline.exe`. You can pass a workspace folder and files to open on startup.

```powershell
cargo run --locked --release -- .\my-project .\my-project\index.html
```

Run the standard test suite with `cargo test --locked`.

## Editing

| Shortcut | Action |
| --- | --- |
| `Ctrl+O` / `Ctrl+Shift+O` | Open a file or folder |
| `Ctrl+N` / `Ctrl+S` / `Ctrl+Shift+S` | New file, save, or save as |
| `Ctrl+Tab` / `Ctrl+W` | Cycle or close tabs |
| `Ctrl+Shift+T` | Reopen the last closed file tab |
| `Ctrl+Shift+PgUp` / `Ctrl+Shift+PgDn` | Reorder the active tab |
| `Ctrl+K S` / `Ctrl+K Ctrl+W` | Save all tabs or close unpinned tabs |
| `Ctrl+F` / `Ctrl+Shift+F` | Find and replace in the file, or search the workspace |
| `Ctrl+P` | Open a file by name or path |
| `Ctrl+Shift+P` / `F1` | Open the command palette |
| `Ctrl+,` | Open Preferences |
| `Ctrl+Shift+X` | Open Extensions |
| `Ctrl+G` | Go to a line |
| `Ctrl+\` | Toggle a split editor with a resizable divider |
| `Ctrl+1` / `Ctrl+2` | Focus either editor pane |
| `Alt+Left` / `Alt+Right` | Go back or forward through editor locations |
| `Alt+Up` / `Alt+Down` | Move the current line or selected lines |
| `F12` | Go to a definition when a language server is configured |
| `Ctrl+/` | Toggle line comments for the current selection |
| `Ctrl+Space` | Request suggestions at the cursor |
| `Alt+Z` | Toggle word wrap |
| `Ctrl+Shift+L` | Start Live Preview |
| `` Ctrl+` `` / `` Ctrl+Shift+` `` | Toggle the terminal panel or open a new shell |

Suggestions show as you type. Use the arrow keys and press **Tab** or **Enter** to insert one. Built-in completions cover HTML, CSS, JavaScript, TypeScript, Rust, C, C++, C#, Java, Lua, Luau, Python, Go, JSON, Markdown, Shell, SQL, TOML, YAML, and XML. Suggestions include keywords, snippets, and identifiers from open files of the same language. Copperline recognizes filenames and extensions and uses the text to identify untitled files and files with unrecognized names. The status bar shows the detected language.

Typing `(`, `[`, or `{` inserts the matching bracket and places the cursor between the pair. Typing an HTML opening tag inserts its closing tag. Copperline also completes `});` when you open a callback block at the end of a JavaScript or TypeScript call statement.

Quick Open accepts partial file names and paths. Type `>` to switch to commands, or `:` followed by a line number and optional column, such as `:12:5`. Drag tabs to reorder them, or right-click a tab to pin it, close neighboring tabs, or copy its file path. Drop a file or folder onto the editor to open it. Run and Debug is a sidebar placeholder.

The integrated terminal starts PowerShell on Windows in the workspace folder. Each session retains its current directory and running processes while the panel is hidden. Use **Copy screen** to copy the visible terminal contents and `Ctrl+C` to interrupt the foreground program.

## Git source control

With Git on `PATH`, open a repository folder and select **Source Control** in the activity bar or press `Ctrl+Shift+G`. The sidebar shows the active branch and groups files into **Changes**, **Staged Changes**, and **Merge Conflicts**. Select a file to see its diff. Use `+` to stage or `−` to unstage, or use a group action to process all files in that group.

Save editor changes before staging. **Commit Staged** creates a local commit using the files already in Git’s index and the message you enter. Run remote operations such as push and pull from the integrated terminal.

## Preferences

Open **File → Preferences → Open Preferences** to change the theme, font size, line numbers, word wrap, suggestions, indentation, and Live Preview destination. **File → Preferences → Keyboard Shortcuts** assigns single-key combinations to editor and workspace commands. Changes persist in `%APPDATA%\Copperline\settings.json`.

Use **Line height** to adjust the space between editor rows. Indentation guides and the clickable code overview can also be toggled in **Preferences**. The overview appears when the editor has room for it.

On Windows, Copperline uses the system's Consolas font for code with Courier New as a fallback, and Segoe UI for interface text. The default editor size is 13.

Use **Import VS Code settings…** to import a `settings.json`, JSONC, or `.code-workspace` file. Copperline reads comments, trailing commas, nested values, and extension-specific keys. It keeps every imported setting under `vscodeSettings` in its own settings file. The import applies supported editor preferences and matching installed color themes. Other keys are preserved for reference.

Copperline also reads `.vscode/settings.json` in the current folder. Supported editor settings include font size, tab size, spaces, word wrap, line number visibility, indentation, and automatic suggestions. Workspace settings override global values. Language blocks such as `[rust]` and `[javascript][typescript]` override general settings in matching files. Use **File → Preferences → Reload Preferences** after editing either settings file.

## Extensions

Open **Extensions** from the activity rail or menu. Choose **Install from file…** for a `.vsix` or `.copperline.json` file, or search **Open VSX** in the Extensions view. Installed packages can be disabled, enabled, updated, or removed. The details list the contributions loaded and any unsupported sections detected in the manifest.

| VSIX contribution | Support |
| --- | --- |
| Snippets | Language scopes, prefixes, tab stops, placeholder defaults, first-choice insertion, and common document variables |
| Color themes | JSON/JSONC theme inheritance, editor and workspace colors, and TextMate foreground selectors |
| Languages | Language names, file extensions, exact file names, and configured language server IDs |
| Syntax grammars | JSON TextMate `match` rules with compatible regular expressions and local repository includes |
| Keyboard shortcuts | Single-key combinations that map to supported editor commands and simple editor-focus conditions |

VSIX imports read the manifest and supported assets. JavaScript extension entry points, debug adapters, extension packs, semantic token extensions, and TextMate `begin`/`end` rules are outside this compatibility layer.

### Native Copperline extensions

Install [the Editor Tools example](examples/editor-tools.copperline.json) to try the native extension format. A native package is one JSON or JSONC file that declares `apiVersion: 1`, `id`, `name`, and `version`. It can contribute snippets, languages, themes, regex grammar rules, shortcuts, and commands. Commands run only when invoked from the command palette, editor context menu, Extensions view, or their assigned shortcut. Each command runs a bounded Rhai script with these editor APIs:

| API | Use |
| --- | --- |
| `document_text()`, `selected_text()` | Read the current buffer or selection |
| `selection_start()`, `selection_end()` | Read zero-based Unicode character offsets |
| `replace_selection(text)`, `set_document(text)`, `set_selection(start, end)` | Edit the buffer or change the selection. Edits participate in undo. |
| `notify(text)`, `copy_text(text)`, `search_workspace(text)` | Send a status message, copy text, or search the workspace |
| `run_action(id)` | Invoke a supported built-in action, for example `editor.action.toggleWordWrap` or `copperline.preview.open` |

Scripts also receive read-only `filename`, `language`, and `has_editor` variables. The script runtime exposes editor operations through this API and applies changes only after successful execution. Setting `editorMenu: true` puts a command in the editor's right-click menu.

## Live Preview

Open a workspace folder and an HTML file, then choose **Run → Live Preview** or press `Ctrl+Shift+L`. Save a new HTML file once to give linked assets a base path. Subsequent HTML, CSS, and JavaScript edits refresh the preview as you type, including unsaved changes in open tabs. The workspace folder is the web root. Without a workspace open, the HTML file’s folder is the web root. **Run → Open preview in browser** launches the same preview in your default browser. **Run → Stop Live Preview** stops the local server.

The built-in server serves static files. Projects that require a bundler, server-side code, or a backend can run their own development server through the integrated terminal.

## Language servers

For project-aware suggestions and import edits, install a compatible language server and configure it through **File → Preferences → Edit language server settings**. Configuration lives in `%APPDATA%\Copperline\language-servers.json` on Windows. Commands are run with the workspace as their working directory. For example, when `rust-analyzer` and `clangd` are on `PATH`:

```json
{
  "rust": { "command": "rust-analyzer" },
  "c": { "command": "clangd" },
  "cpp": { "command": "clangd" }
}
```

Use `args` for command-line arguments and `initializationOptions` for server-specific options. Save the file, then choose **File → Preferences → Reload language server settings**. The server starts when a saved file of its language requests completion or a definition. Built-in completions are available before the server responds.

## Credits

The app uses the [color logo](assets/brand/icon.jpg) for its icon and the [monochrome logo](assets/brand/splash.jpg) for the empty editor splash.

The ribbon and activity rail use unmodified [Codicons by Microsoft](https://github.com/microsoft/vscode-codicons), published under [CC BY 4.0](assets/codicons/LICENSE).

Explorer, tabs, and breadcrumbs use [Seti UI by Jesse Weed](https://github.com/jesseweed/seti-ui), from [the Seti theme in VS Code](https://github.com/microsoft/vscode/tree/0c34241406a70115d2af5af4f954a5801ca7c992/extensions/theme-seti). The font is unpacked from WOFF to TrueType. See the [MIT license](assets/seti/LICENSE.txt) and [third-party notices](assets/seti/ThirdPartyNotices.txt).
