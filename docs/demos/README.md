# How it works

Short demos of what Simple IDE can do. A yellow ring marks a click; the line under the window says what is pressed.

## Files and projects

### Create and rename files in the tree
*Since 0.5.7, changed in 0.5.11, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72*

A right click offers New File… and Rename…; an open file follows its new name.

![A new file is made in a folder and gets another name](files.gif)

### The tree opens as you left it
*Since 0.5.69, changed in 0.5.72*

The folders you had expanded are expanded again at a start, after an update and when you change the project.

![Folders are expanded, the program is closed and started again, the same folders are expanded](tree-folders.gif)

### A project remembers its tabs and folders
*Since 0.5.80*

The program lists the projects you opened. The tabs, the panels and the expanded folders are kept in the project, in its folder `.side`.

![A file is opened, the program is closed and started with no folder, the project is chosen from the list and opens as it was](project-state.gif)

### Show the open file in the tree
*Since 0.5.70, changed in 0.5.71, changed in 0.5.72*

The crosshair above the tree opens the folders of the file on screen, selects its row and gives the tree the keyboard.

![The crosshair button finds the open file in a closed folder](locate-file.gif)

### Recent projects
*Since 0.4.0, changed in 0.5.52, changed in 0.5.70, changed in 0.5.71, changed in 0.5.72*

The folder button at the left end of the top bar lists the projects opened lately and finds one by a part of its name.

![The list of recent projects opens and is searched](projects.gif)

## Editor

### The temporary tab
*Since 0.5.26, changed in 0.5.36, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72*

A click on a file shows it in a tab that the next click uses again. A double click, Enter or an edit keeps it.

![Files are clicked one after another; a double click keeps one open](preview-tabs.gif)

### Drag tabs
*Since 0.5.32, changed in 0.5.52, changed in 0.5.54, changed in 0.5.57, changed in 0.5.72*

Tabs of the editor and of the terminal change places by dragging: the dragged tab follows the pointer and the others make room.

![A tab is dragged along its strip while the other tabs slide aside](drag-tabs.gif)

### Find and replace in a file
*Since 0.5.27, changed in 0.5.34, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72*

Ctrl+F marks every match as you type; Enter goes to the next one, Shift+Enter to the one before. Ctrl+H adds replace,
and with the regular expression toggle on `$1` in the replacement puts in what the first group found.

![A word is found, then a regular expression with a group replaces two fields' type everywhere](find.gif)

### Files save themselves
*Since 0.5.67, changed in 0.5.68, changed in 0.5.72*

A second after you stop typing the file on disk has your text. What a crash cut off is there again at the next start.

![A line is typed and the terminal shows it in the file at once; the app is killed in the middle of the next edit and brings it back](unsaved-edits.gif)

### Markdown preview
*Since 0.5.2, changed in 0.5.52, changed in 0.5.56, changed in 0.5.57, changed in 0.5.72*

Preview shows a Markdown file as a page, with its local images and with code in the colours of its language.

![A Markdown file turns into a page](markdown-preview.gif)

### Icons in the tree, and a page in your browser
*Since 0.5.72*

Files of known types have coloured icons. An HTML file has a button for each browser of the system, the default one first.

![Files with icons in the tree; the buttons over an HTML file open it in a browser](browsers.gif)

### Changes made by other programs
*Since 0.5.24, changed in 0.5.40, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72*

An open file shows what another program writes into it, and stays where you were reading.

![A command changes the open file and the editor shows it](disk-changes.gif)

### Compare before overwriting
*Since 0.5.33, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72*

When the file changed on disk while you edited it, a save asks first and shows both versions side by side.

![A save finds a change on disk and compares the two versions](compare.gif)

### Large files
*Since 0.5.37, changed in 0.5.52, changed in 0.5.57, changed in 0.5.61, changed in 0.5.72*

A file of 50 MB and more opens read-only at once and is read as you scroll; Ctrl+F finds in all of it.

![A log of 900,000 lines is opened, scrolled, read at its end and searched](large-file.gif)

### Select and copy in a large file
*Since 0.5.47, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72*

A drag, a double or triple click or Ctrl+A selects, Shift with the arrows extends the selection; Ctrl+C copies, up to
16 MB at a time.

![Lines of a large file are selected, copied and pasted into the terminal](large-copy.gif)

### Zoom an image
*Since 0.5.50, changed in 0.5.52, changed in 0.5.57, changed in 0.5.64, changed in 0.5.72*

The wheel zooms at the pointer, a drag moves the image, a double click shows it whole again.

![An image is zoomed with the wheel, moved and shown whole again](image-zoom.gif)

## Terminal and window

### Name a terminal's tab
*Since 0.5.51, changed in 0.5.52, changed in 0.5.72*

Double-click the tab, type a name and press Enter; an empty name brings the old one back.

![A terminal's tab is renamed with a double click](terminal-names.gif)

### Claude Code's session names its tab
*Since 0.5.76*

A tab you did not name shows the name of the Claude Code session in it.

![A session is renamed in Claude Code and the tab follows, until Claude Code ends](session-names.gif)

### File names in the terminal
*Since 0.5.42, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72*

A click on a name such as `src/sky.rs:14` opens the file at that line.

![A file name printed by grep is clicked and opens at its line](terminal-link.gif)

### Claude Code knows what you look at
*Since 0.5.39, changed in 0.5.45, changed in 0.5.52, changed in 0.5.57, changed in 0.5.58, changed in 0.5.72*

Claude Code in the window's terminal is connected at once: the open file and the selected text go along with your next
message. A chat elsewhere connects with `/ide`.

![Claude Code in the terminal is connected and shows that four lines are selected](claude-ide.gif)

### Add to Chat
*Since 0.5.58, changed in 0.5.67, changed in 0.5.68, changed in 0.5.70, changed in 0.5.71, changed in 0.5.72*

Add to Chat in the menu of a text, a file or a folder puts it into Claude Code's prompt.

![Selected lines are added to the prompt of Claude Code from the menu](add-to-chat.gif)

### Claude Code's changes in a tab
*Since 0.5.58, changed in 0.5.59, changed in 0.5.72*

A change Claude Code asks about opens beside the file as it is now. You accept it, edit it first or reject it.

![Claude Code proposes an edit, the tab shows both versions, the user edits the proposed text and accepts it](claude-changes.gif)

### Open a folder with an agent
*Since 0.5.82*

Open with Agent in the menu of the file tree starts Claude Code, Codex or another agent in a terminal of that folder. It lists the installed ones.

![The menu of a folder lists two installed agents; the chosen one starts in a new terminal of the folder](open-with-agent.gif)

### Agents see what you see
*Since 0.5.45, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72*

An AI agent connected through MCP reads what you selected and shows you files in the window.

![The agent tools are switched on; an agent in the terminal names the selected function and opens the file that calls it](agent-files.gif)

### Agents have terminals of their own
*Since 0.5.53, changed in 0.5.66, changed in 0.5.72, changed in 0.5.82*

An agent runs its commands in tabs you can watch. In your own terminal it types only after you allow the exact text. A tab of
its own is yours once you click into it, until you return it. Keep as Mine makes it yours for good; Give to Agent in a tab's menu lets
agents work in a terminal of yours.

![An agent runs a check in a tab marked with a robot, then asks to type a command in the user's terminal and is allowed; the user takes the agent's tab, returns it, then keeps it, and gives their own terminal to the agent](agent-terminals.gif)

### Move a panel
*Since 0.5.4, changed in 0.5.52, changed in 0.5.57, changed in 0.5.72*

The menu of a panel's tabs moves it to any side of the other panels.

![The terminal moves from below the editor to its right](panels.gif)

### A shell that cannot start
*Since 0.5.60, changed in 0.5.72*

Its tab stays and a notice says why; once the shell is repaired, Try Again starts it in the same tab.

![A terminal's tab says its shell did not start; Try Again starts it in the same tab](terminal-try-again.gif)

### The program that runs the terminals stops
*Since 0.5.75*

The tabs stay and say what happened; Restart Terminal starts a new shell in the same tab.

![Two terminals; the program that runs them is stopped, both tabs stay, Restart Terminal starts a new shell](terminal-host-stopped.gif)
