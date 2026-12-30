# How it works

Short demos of what Simple IDE can do. A yellow ring marks a click; the line under the window says what is pressed.

## Files and projects

### Create and rename files in the tree
*Since 0.5.7, changed in 0.5.11, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.87, changed in 0.5.89, changed in 0.5.91*

A right click offers New File… and Rename…; an open file follows its new name.

![A new file is made in a folder and gets another name](files.gif)

### The tree opens as you left it
*Since 0.5.69, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

The folders you had expanded are expanded again at a start, after an update and when you change the project.

![Folders are expanded, the program is closed and started again, the same folders are expanded](tree-folders.gif)

### A project remembers its tabs and folders
*Since 0.5.80, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

The program lists the projects you opened. The tabs, the panels and the expanded folders are kept in the project, in its folder `.side`.

![A file is opened, the program is closed and started with no folder, the project is chosen from the list and opens as it was](project-state.gif)

### Show the open file in the tree
*Since 0.5.70, changed in 0.5.71, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

The crosshair above the tree opens the folders of the file on screen, selects its row and gives the tree the keyboard.

![The crosshair button finds the open file in a closed folder](locate-file.gif)

### Hide what you do not want to see
*Since 0.5.87, changed in 0.5.89, changed in 0.5.91*

"Hide" in the menu of a file or a folder takes it out of the tree of this project, and Undo brings it back. The eye above the
tree shows the hidden files with a sign.

![A folder is hidden, the eye shows it and the Git folder with a sign, and Undo brings it back](hide-files.gif)

### Rename and delete from the keyboard
*Since 0.5.86, changed in 0.5.89*

Ctrl+Shift+E (macOS: Cmd+Shift+E) goes to the file tree; there F2 renames the selected file and Delete (macOS: Cmd+Backspace) moves it to the trash.

![From the editor to the tree by key, a file is renamed and another is moved to the trash](tree-keys.gif)

### Recent projects
*Since 0.4.0, changed in 0.5.52, changed in 0.5.70, changed in 0.5.71, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

The folder button at the left end of the top bar lists the projects opened lately and finds one by a part of its name.

![The list of recent projects opens and is searched](projects.gif)

## Editor

### The temporary tab
*Since 0.5.26, changed in 0.5.36, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

A click on a file shows it in a tab that the next click uses again. A double click, Enter or an edit keeps it.

![Files are clicked one after another; a double click keeps one open](preview-tabs.gif)

### Drag tabs
*Since 0.5.32, changed in 0.5.52, changed in 0.5.54, changed in 0.5.57, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

Tabs of the editor and of the terminal change places by dragging: the dragged tab follows the pointer and the others make room.

![A tab is dragged along its strip while the other tabs slide aside](drag-tabs.gif)

### Tabs and panels by key
*Since 0.5.86, changed in 0.5.89*

Ctrl+Page Down and Ctrl+Page Up change the tab, Ctrl+W or Ctrl+F4 closes it and Ctrl+\ splits the panel to the right; on macOS Cmd+Shift+] and [, Cmd+W and Cmd+\.

![A key shows the next tab, another closes it, a third splits the terminal's panel](tab-keys.gif)

### Tabs that do not fit
*Since 0.5.85, changed in 0.5.86, changed in 0.5.89*

A panel with more tabs than fit gets a button at its end; it lists the hidden ones, and a click shows the tab.

![The button at the end of the tabs lists three hidden ones; a click on one shows it](hidden-tabs.gif)

### Find and replace in a file
*Since 0.5.27, changed in 0.5.34, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

Ctrl+F marks every match as you type; Enter goes to the next one, Shift+Enter to the one before. Ctrl+H adds replace,
and with the regular expression toggle on `$1` in the replacement puts in what the first group found.

![A word is found, then a regular expression with a group replaces two fields' type everywhere](find.gif)

### Keys for matches and the preview
*Since 0.5.86, changed in 0.5.89*

F3 and Shift+F3 (macOS: Cmd+G and Cmd+Shift+G) step through the matches from the find field or the text. Ctrl+Shift+V
(macOS: Cmd+Shift+V) switches a Markdown file between preview and source.

![Matches are stepped through with F3, then a Markdown file is shown as a page and as source again with Ctrl+Shift+V](match-preview-keys.gif)

### Files save themselves
*Since 0.5.67, changed in 0.5.68, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

A second after you stop typing the file on disk has your text. What a crash cut off is there again at the next start.

![A line is typed and the terminal shows it in the file at once; the app is killed in the middle of the next edit and brings it back](unsaved-edits.gif)

### Markdown preview
*Since 0.5.2, changed in 0.5.52, changed in 0.5.56, changed in 0.5.57, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

Preview shows a Markdown file as a page, with its local images and with code in the colours of its language.

![A Markdown file turns into a page](markdown-preview.gif)

### Icons in the tree, and a page in your browser
*Since 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

Files of known types have coloured icons. An HTML file has a button for each browser of the system, the default one first.

![Files with icons in the tree; the buttons over an HTML file open it in a browser](browsers.gif)

### Changes made by other programs
*Since 0.5.24, changed in 0.5.40, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

An open file shows what another program writes into it, and stays where you were reading.

![A command changes the open file and the editor shows it](disk-changes.gif)

### Compare before overwriting
*Since 0.5.33, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

When the file changed on disk while you edited it, a save asks first and shows both versions side by side.

![A save finds a change on disk and compares the two versions](compare.gif)

### Large files
*Since 0.5.37, changed in 0.5.52, changed in 0.5.57, changed in 0.5.61, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

A file of 50 MB and more opens read-only at once and is read as you scroll; Ctrl+F finds in all of it.

![A log of 900,000 lines is opened, scrolled, read at its end and searched](large-file.gif)

### Select and copy in a large file
*Since 0.5.47, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

A drag, a double or triple click or Ctrl+A selects, Shift with the arrows extends the selection; Ctrl+C copies, up to
16 MB at a time.

![Lines of a large file are selected, copied and pasted into the terminal](large-copy.gif)

### Zoom an image
*Since 0.5.50, changed in 0.5.52, changed in 0.5.57, changed in 0.5.64, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

The wheel zooms at the pointer, a drag moves the image, a double click shows it whole again.

![An image is zoomed with the wheel, moved and shown whole again](image-zoom.gif)

### Git in the tree and the editor
*Since 0.5.85, changed in 0.5.86, changed in 0.5.89*

The tree colours files that are changed, added, new or ignored. A bar beside the line numbers marks each changed place;
a click on it shows the committed lines, and Rollback brings them back.

![The tree of a Git project has coloured names; a click on a mark shows the old and the new line, Rollback restores the old one](git-changes.gif)

### Git Blame
*Since 0.5.85, changed in 0.5.86, changed in 0.5.89*

Git Blame in the menu of the line numbers shows the date and the author of the last change of each line.

![A right click on the line numbers offers Git Blame; a column with dates and authors appears beside the text](git-blame.gif)

## Terminal and window

### Name a terminal's tab
*Since 0.5.51, changed in 0.5.52, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

Double-click the tab, type a name and press Enter; an empty name brings the old one back.

![A terminal's tab is renamed with a double click](terminal-names.gif)

### Terminals by key
*Since 0.5.86, changed in 0.5.89*

Ctrl+` shows and hides the terminal, Ctrl+Shift+` opens a new one, from inside a terminal too.

![A key hides the terminal and shows it again, another opens a new one](terminal-keys.gif)

### Claude Code's session names its tab
*Since 0.5.76, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

A tab you did not name shows the name of the Claude Code session in it.

![A session is renamed in Claude Code and the tab follows, until Claude Code ends](session-names.gif)

### File names in the terminal
*Since 0.5.42, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

A click on a name such as `src/sky.rs:14` opens the file at that line.

![A file name printed by grep is clicked and opens at its line](terminal-link.gif)

### Claude Code knows what you look at
*Since 0.5.39, changed in 0.5.45, changed in 0.5.52, changed in 0.5.57, changed in 0.5.58, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

Claude Code in the window's terminal is connected at once: the open file and the selected text go along with your next
message. A chat elsewhere connects with `/ide`.

![Claude Code in the terminal is connected and shows that four lines are selected](claude-ide.gif)

### Add to Chat
*Since 0.5.58, changed in 0.5.67, changed in 0.5.68, changed in 0.5.70, changed in 0.5.71, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.87, changed in 0.5.89, changed in 0.5.91*

Add to Chat in the menu of a text, a file or a folder puts it into Claude Code's prompt.

![Selected lines are added to the prompt of Claude Code from the menu](add-to-chat.gif)

### Claude Code's changes in a tab
*Since 0.5.58, changed in 0.5.59, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

A change Claude Code asks about opens beside the file as it is now. You accept it, edit it first or reject it.

![Claude Code proposes an edit, the tab shows both versions, the user edits the proposed text and accepts it](claude-changes.gif)

### Open a folder with an agent
*Since 0.5.82, changed in 0.5.85, changed in 0.5.86, changed in 0.5.87, changed in 0.5.89, changed in 0.5.91*

Open with Agent in the menu of the file tree starts Claude Code, Codex or another agent in a terminal of that folder. It lists the installed ones.

![The menu of a folder lists two installed agents; the chosen one starts in a new terminal of the folder](open-with-agent.gif)

### Agents see what you see
*Since 0.5.45, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89, changed in 0.6.7*

An AI agent connected through MCP reads what you selected and shows you files in the window.

![The agent tools are switched on; an agent in the terminal names the selected function and opens the file that calls it](agent-files.gif)

### Agents have terminals of their own
*Since 0.5.53, changed in 0.5.66, changed in 0.5.72, changed in 0.5.82, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

An agent runs its commands in tabs you can watch. In your own terminal it types only after you allow the exact text. A tab of
its own is yours once you click into it, until you return it. Keep as Mine makes it yours for good; Give to Agent in a tab's menu lets
agents work in a terminal of yours.

![An agent runs a check in a tab marked with a robot, then asks to type a command in the user's terminal and is allowed; the user takes the agent's tab, returns it, then keeps it, and gives their own terminal to the agent](agent-terminals.gif)

### Move a panel
*Since 0.5.4, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

The menu of a panel's tabs moves it to any side of the other panels.

![The terminal moves from below the editor to its right](panels.gif)

### A shell that cannot start
*Since 0.5.60, changed in 0.5.72, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

Its tab stays and a notice says why; once the shell is repaired, Try Again starts it in the same tab.

![A terminal's tab says its shell did not start; Try Again starts it in the same tab](terminal-try-again.gif)

### The program that runs the terminals stops
*Since 0.5.75, changed in 0.5.85, changed in 0.5.86, changed in 0.5.89*

The tabs stay and say what happened; Restart Terminal starts a new shell in the same tab.

![Two terminals; the program that runs them is stopped, both tabs stay, Restart Terminal starts a new shell](terminal-host-stopped.gif)

### Change the keyboard shortcuts
*Since 0.5.86, changed in 0.5.87, changed in 0.5.89, changed in 0.5.92, changed in 0.6.4*

The gear opens Settings, which lists the keyboard shortcuts with a search. Click a key, press the new one, then Enter: it
acts at once. Project sets a key for this project alone, and Undo takes the last change back.

![A shortcut is found, changed and used, then another is set for this project alone and undone](settings-shortcuts.gif)

### Choose what the file tree hides
*Since 0.5.87, changed in 0.5.89, changed in 0.5.92, changed in 0.5.93, changed in 0.6.3, changed in 0.6.4, changed in 0.6.7*

The page File Tree of Settings has the list: names, paths and patterns, for every project or for the open one. A project can
show what the others hide.

![A project hides a pattern of its own and shows a name that the global list hides](settings-file-tree.gif)

### Pick what to hide in the tree itself
*Since 0.5.93, changed in 0.6.3, changed in 0.6.4, changed in 0.6.7*

"Pick in Tree" on the page File Tree of Settings: a click on a file or a folder hides it, another shows it again, and Done
brings Settings back.

![Two folders are hidden by a click each in the tree, one is shown again, and Settings lists the other](pick-in-tree.gif)

### See which agents are found, and give your own path
*Since 0.5.92, changed in 0.5.94, changed in 0.5.95, changed in 0.6.4*

Settings has a page Agents: the program that Open with Agent starts for each coding agent, and where it was found. Click a
path to give another program; the arrow brings the default back.

![An agent gets a path of its own after a wrong one is refused, then its default again](settings-agents.gif)

### Switch parts of the program off
*Since 0.6.7*

The page Components of Settings has a switch for every part; a change is saved at once and acts at the next start, and a part
that others need asks first.

![A part is switched off, one that others need asks first and marks two rows, and a click takes the first change back](settings-components.gif)

### Restart to make a switch act
*Since 0.6.9*

Restart Now on the page Components starts the window again with the switches as you left them. When that would end a running
program or lose an unsaved file, it names them and asks first.

![With a program running in a terminal, a part is switched off, Restart Now asks and the new window comes up](settings-restart.gif)

### Restart to Update keeps the terminals
*Since 0.6.2*

The programs in the terminals run on through Restart to Update, and the new window shows the same shells.

![A counter prints once a second, the update is installed and the window restarts, and the counter goes on in the new window](restart-update.gif)
