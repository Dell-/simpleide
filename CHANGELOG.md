# Release notes

What a user sees change, newest first.

## Unreleased

## 0.6.13
- The file tree hides `.side`, `.vscode` and the other settings folders of editors also when you had changed the Global list of hidden files before 0.5.89: your list gets the names that a new version adds, once. What you added stays, and a name you take off stays off.

## 0.6.12
- Windows: the archive and an update now bring a second program, `simple-ide-terminal-host.exe`. It is not used yet; keep it beside `simple-ide.exe`, in a folder of their own.

## 0.6.11
- On Windows, Ctrl+C stops programs in terminals again after a restart and in a window opened from another one.
- A program started while the window restarts no longer ends with it when the programs it kept had already ended.
- A file's name with line breaks or direction signs is shown cleaned in its tab and in questions.

## 0.6.10
- After a restart, two terminals with the same name are told apart by a number.
- A terminal that is not back yet no longer points to the old window once that window is closed or gone.

## 0.6.9
- The page "Components" of Settings has a button "Restart Now": it starts the window again, so the parts you switched act at once. You no longer close and open simple-ide yourself.
- When the restart would end a running program or lose unsaved changes, it asks first and names them. With unsaved files you choose "Save and Restart", "Restart Without Saving" or "Cancel".
- The line at the bottom of that page now says how many changes wait for a restart, names a newer installed version that the restart also starts, and says why a restart failed.

## 0.6.8
- Windows has terminals. They run PowerShell 7 when it is installed (not the one from the Microsoft Store), else Windows PowerShell. Simple IDE needs Windows 10 1809 or later.
- On Windows a restart or an update ends the terminals, as closing the window does. If a program is running, a question names it first.
- On Windows a program or a second Simple IDE window that you start from a terminal ends with that terminal; the second window does not ask about unsaved files then.
- On Windows typing `exit` in a terminal also ends the programs you started from it, without asking.
- On Windows, when you paste several lines, PowerShell runs them one by one at once.
- The Windows terminal was checked by test programs and in the real window on one Windows PC with an NVIDIA card. Copying with the mouse, switching the keyboard language and network folders were not tried there.

## 0.6.7
- The page "Components" of Settings has switches: a part is switched off or on at once in your settings and the change acts at the next start. Nothing that runs is stopped. A part that others need asks first, and names the parts that go off with it. There is no restart button for this yet: close the window and start simple-ide again.
- While Terminal is off, a project whose layout changes forgets its terminal tabs: they do not come back when Terminal is switched on again.
- When Terminal or "Background terminals" is switched off, Restart to Update now ends the terminals and its question says which part goes off, also when the new version could have kept them.

## 0.6.6
- Restart to Update stops and says "the running programs cannot be handed over" when it had promised to keep your terminals and cannot. Before, it went on and ended their programs.

## 0.6.5
- A copy of simple-ide without its second program, `simple-ide-terminal-host`, or one that cannot use the folder that program needs, now keeps its terminals. They end with the window, also at a restart or an update, and a notice named "Background terminals" says why.

## 0.6.4
- Settings has a page "Components": the parts of the program and what each adds. The page only shows this; nothing can be switched off there yet.

## 0.6.3
- "Pick in Tree" on the Global side now hides the very file or folder you click, by its path in the project, in every project, and no longer everything of that name in any folder. The list and the line with "Undo" show the whole path, and a rule that is a name alone says "in any folder". Rows you picked before stay as they are.

## 0.6.2
- Restart to Update now keeps your terminals on Linux and macOS: the programs run on and the screens come back. The update to this version still closes them; the ones after it keep them. Nobody has tried it on a Mac yet. (Windows has no terminals yet.)
- macOS: the terminals of a window run in a second program, `simple-ide-terminal-host`, as on Linux. Keep it in one folder with `simple-ide`: without it there are no terminals.

## 0.6.1
- The same as 0.6.0, which did not come out for everyone: a check of its build on macOS was wrong and is corrected. Nothing changes in the app.

## 0.6.0
- New since 0.5.87, the last public version: a page "Agents" in Settings shows where each coding agent was found and takes a path of your own; "Pick in Tree" hides files and folders by a click in the tree; and the file tree hides the folders where editors keep their settings.

## 0.5.95
- On the page "Agents" of Settings the line that explains the page is no longer cut in a small window, and the headings stay apart from the rows when you scroll.
- "Open with Agent" starts the agent by its whole path until your shell has said what its `PATH` is, or when it does not say, so a file of the same name in the project is never started by mistake. An alias of that name is not used then.

## 0.5.94
- On the page "Agents" of Settings you can now give an agent's path yourself: click its row, type the path or choose the file with "Browse…", and save. "Reset to Default" goes back to what is found by itself, and "Undo" takes either change back.

## 0.5.93
- "Pick in Tree" on the File Tree page of Settings: click files and folders in the tree itself to hide them or show them again, in this project or in every one, then press Done to come back to Settings.

## 0.5.92
- Settings has a page "Agents": for each coding agent it shows the program that "Open with Agent" starts and where it was found, or "Not found". The page only shows this; nothing can be changed there yet.

## 0.5.91
- On Linux and macOS "Open with Agent" also finds the agents on the `PATH` of your shell, so it offers the same ones whether the app was started from the desktop or from a terminal. It says "No agent found" when there are none. Cursor is also found under its newer name `grok`, and as `agent` in Cursor's own folder.

## 0.5.90
- On a system where simple-ide has no terminals, cannot use the trash or cannot copy a link yet, trying one says so, with a "Report on GitHub" button that opens a new issue for you to submit. Until now a click on "Open in Terminal" did nothing.
- On Windows "Open with Agent" finds agents installed in more of the usual folders. Starting one needs a terminal, which simple-ide does not have on Windows yet.

## 0.5.89
- The file tree hides the folders where editors keep a project's settings: `.side`, `.idea`, `.vscode`, `.vs`, `.zed`, `.fleet`, `.cursor` and `.windsurf`. The eye button shows them, and the page "File Tree" of Settings takes a name off the list. If you changed the Global list before, add the new names there with "Add…"; "Reset All to Defaults…" adds them too, but takes your own names off.
- The file tree tells you when a file you make, paste or rename there is hidden at once: the line under the tree names the rule and offers "Always Show".
- A file or folder you hid in a project stays hidden after you rename it, or a folder above it, in the file tree.

## 0.5.88
- "Open with Agent" finds agents installed in more of the usual folders on Linux and macOS, for example Codex installed through nvs, or a program from pnpm, fnm, mise or asdf.

## 0.5.87
- You decide what the file tree hides: "Hide" in the menu of a file or a folder hides it in this project, with "Undo" under the tree, and "Always Show" brings one back.
- Settings has a page "File Tree": add and remove hidden names, paths and patterns like `*.log`, for every project or for the open one. The first six names can be removed too, and one project can show what the others hide. There you can also show everything, or hide what your system hides. A list that arrives with someone else's project hides nothing before you accept it.

## 0.5.86
- Settings: a gear left of "Open Project…" opens a window with the keyboard shortcuts of your system and a search. Click a key and press the new one; a row takes up to eight keys, and a key can be removed. A key that another row has in the same place is moved only when you say so, and the new keys act at once.
- Settings: "Global" holds your keys for every project, "Project" the keys of the open one, kept in its `.side/keys`: they apply while that project is open, over yours.
- Settings: "Show Changed" lists only what you changed, a reset brings one row back, "Reset All" all of them after a question, and "Undo" takes back the last change.
- Keys for the window: Ctrl+Page Down and Ctrl+Page Up go to the next and the previous tab (macOS: Cmd+Shift+] and Cmd+Shift+[), Ctrl+W or Ctrl+F4 closes the tab (macOS: Cmd+W, as before), Ctrl+\ splits the panel to the right (on macOS Cmd+\ does), Ctrl+O opens a folder (macOS: Cmd+O) and Ctrl+R opens a project. In a terminal Ctrl+W, Ctrl+R, Ctrl+O and Ctrl+\ still go to the program; Ctrl+F4 and Ctrl+Page Down and Up no longer do.
- The file tree has keys: F2 renames, Delete moves to the trash, Ctrl+C and Ctrl+V copy and paste (on macOS Cmd+Backspace, Cmd+C and Cmd+V), and Ctrl+Shift+E (macOS: Cmd+Shift+E) goes to the file tree. Collapsing a folder unselects its files. After a rename or a delete the keyboard stays on the right row. A held Delete moves one file only; on macOS let go of Cmd before deleting the next one.
- The file tree no longer shows `.git`, `.svn`, `.hg`, `.jj`, `.DS_Store` and `Thumbs.db`. The new eye button in its header shows them, marked as hidden, and hides them again. Other files that start with a dot stay visible.
- The terminal has keys: Ctrl+` shows and hides it, Ctrl+Shift+` opens a new one, from inside a terminal too.
- A terminal that an agent controls has a thin yellow frame, and the robot stands on its tab only then: both go as soon as you take the terminal. While an agent asks for a terminal you have, its tab shows a yellow robot with "?".
- Every file in the file tree has an icon: a file of an unknown type shows a plain sheet.
- macOS: the usual keys work. In a terminal Cmd+C and Cmd+V copy and paste, Cmd or Option with the arrows, Backspace and Delete move and delete by line and by word, and Option with a letter types the character of your keyboard layout. For the window: Cmd+W closes the tab, Cmd+Q quits, Cmd+M minimises, Cmd+H hides, Ctrl+Cmd+F is full screen. In the editor Cmd+Option+F opens Replace.
- Linux: Ctrl+Insert and Shift+Insert copy and paste in a terminal.
- Linux and Windows: Ctrl+Shift+Z is Redo in the editor.
- In the editor F3 and Shift+F3 (macOS: Cmd+G and Cmd+Shift+G) go to the next and the previous match, and Ctrl+Shift+V (macOS: Cmd+Shift+V) switches a Markdown file between preview and source.
- Settings that arrived in a project's `.side` folder from outside, with a clone, a copy or a pull, are no longer used without asking, a project's shortcuts included: the app names the files and asks. If you stay on the defaults, the files stay in the project until a change of yours replaces one. "Ask Again…" on the Project side of Settings brings the question back. While the project is open you can also write your own settings back over them; what they replace can be taken back from git if it was committed.
- A project from someone else can no longer hang the app or fill the memory when it is opened, by a link in its `.side` folder that leads to no real file.

## 0.5.85
- Git in the file tree: the names of changed, added, renamed, untracked and ignored files have their own colours, and the tooltip says the state.
- Git in the editor: a mark beside each line that differs from the last commit; a click on it shows the change, goes to the next one or takes it back. "Git Blame" in the menu of the line numbers shows who changed each line and when.
- Git is a part of its own, "Git" in Components: without it the tree and the editor work as before. A program that the opened repository names in its own settings is never run.
- A new look: panels with round corners, new colours, and tabs that scroll when they do not fit, with a list of them all.
- The editor uses JetBrains Mono where it is installed.

## 0.5.84
- The app has its icon on all three systems: on macOS in Finder and the Dock, on Windows on the program and in the taskbar, on Linux also where the program was not installed, on X11. A `Simple IDE.app` you put into Applications by hand gets it when you replace it with the new one; its own update changes only the program inside.

## 0.5.83
- macOS: the app can be installed and updated with Homebrew: `brew install dell-/tap/simple-ide`. The update button then names the command: `brew upgrade dell-/tap/simple-ide`.

## 0.5.82
- A terminal an agent opened can be made your own: "Keep as Mine" on its badge or in its tab's menu. It is then like the ones you opened, and agents ask before they touch it.
- "Give to Agent" in the menu of a terminal's tab lets agents work in any terminal of yours without asking, until you take it back.
- "Open with Agent" in the menu of the file tree starts Claude Code, Codex, Gemini CLI or another agent in a terminal of that folder. It lists only the agents that are installed.
- The special items of the menus have icons: Open in Terminal, New File and New Folder in the tree, Split, Move and the agents' items on a tab.

## 0.5.81
- Windows: the app starts without a console window.
- macOS: the release holds `Simple IDE.app`, which starts without Terminal. Install it by hand once in place of the program you unpacked before.
- macOS: a terminal starts a login shell, so it finds the programs your profile puts on the `PATH` when the app is started from Finder.

## 0.5.80
- The recently opened projects are now remembered on macOS and Windows too. The list is kept in `.simple-ide` in your home folder on every system.
- What belongs to a project is kept in the project, in its folder `.side`, on every system: the open tabs, the panels and the expanded folders of the tree. The folder appears at the first change you make to them, not when you open a project. What an older version kept on Linux and macOS comes back.
- A tab of a file outside the project does not come back with the project any more.

## 0.5.79
- On a very busy disk a new terminal waits for its host as long as it needs instead of giving up after 2 seconds (Linux).

## 0.5.78
- On macOS and Windows the app now updates itself as on Linux: it downloads the new version, installs it at a click of Update and restarts into it. It does so in the folder you unpacked it into and keeps its files there in `.simple-ide`.

## 0.5.77
- On macOS and Windows the update button now shows when a new version is out: it says what changed and opens the page to download it from. The app does not install it by itself there yet.

## 0.5.76
- The tab of a terminal now shows the name of the Claude Code session in it, unless you named the tab yourself. The name follows `/rename`; after Claude Code ends the tab is "bash 1" again.
- On macOS Delete in the menu of the file tree, and Replace when pasting, move the old file or folder to the Trash.
- On macOS the mark of the keyboard language now shows at the cursor of a terminal when you change the language, as in other programs, and accents and other text of several keys can be typed there.

## 0.5.75
- On Linux the terminals of a window now run in a second program, simple-ide-terminal-host; they work as before.
- On Windows a notice at the start says that terminals do not work there yet, instead of a failed terminal in every folder.
- When the terminal host of a window stops, each of its terminals keeps its tab, says so there, and Restart Terminal starts a new shell in it.
- A terminal that does not start says why.

## 0.5.74
- Add to Chat now writes to the Claude Code you look at: the terminal with the focus or on the screen first, then the one you used last. A terminal that was hidden comes to the front (Linux).

## 0.5.73
- Updates from GitHub now come from github.com/Dell-/simpleide.

## 0.5.72
- Files save themselves a second after you stop typing, and when you close a tab or the window; there is nothing to switch on. When another program changed the file meanwhile, nothing is overwritten: Compare and Overwrite are offered.
- Files of known types have a coloured icon in the tree.
- An HTML file has a button for each browser installed in the system, the default one first: a click opens the file there (Linux).

## 0.5.71
- The project button is now at the left end of the window's top bar, where other apps have File.
- Add to Chat has a robot icon in the menus.

## 0.5.70
- A crosshair button right of the project button shows the open file in the tree and puts the focus on it.
- The menu of a text no longer begins with Go to Definition and Show Code Actions, which never worked here.

## 0.5.69
- The file tree opens with the folders you had expanded, at a start, after an update and when you change the project.

## 0.5.68
- Auto Save is gone from the menu of a text: Ctrl+S saves, and edits you did not save are kept and come back by themselves.

## 0.5.67
- Edits you did not save come back after the window closes, the app restarts or crashes; closing the window or the project no longer asks about them.
- Right-click a text, Auto Save: edits save themselves a second after you stop typing. It is off until you switch it on.

## 0.5.66
- The badge on an agent's terminal is blue while you have it, and yellow with a frame around the terminal while the agent asks for it.

## 0.5.65
- A large file: a double click right after Ctrl+C no longer loses the copy or copies other text.
- A large file: Ctrl+Shift+End takes the end the file had when you pressed it.
- A large file: a drag no longer goes on scrolling after a key brings another tab in front.
- A large file: a read error is said also while a jump into the file is still on its way.
- A tab you hold or drop is drawn under a message, not over it.
- A file that was deleted is left out without a message when its project is opened again.

## 0.5.64
- A picture stands in the middle of its panel.
- The loading bar runs along the panel's top edge and no longer moves the text.
- Ctrl+Home from far right in a long line brings the start of the text into view.
- A save that was refused and then undone leaves no dot on the tab.
- A refused save says when the disk is read-only or its folder is closed to you.
- Colours are right for `~` paths in YAML, regular expressions after `return`, Python class names and nested TOML arrays.

## 0.5.63
- The lock on the tab of a read-only file stays whole when the tabs have little room.
- A file that cannot be opened no longer leaves an empty Editor panel behind.
- The file tree keeps up with a folder whose files change in quick succession.

## 0.5.62
- A terminal an agent opened is yours once you click into it: the agent types there again after you press Return to Agent.

## 0.5.61
- Find works in a large file: Ctrl+F marks the matches, counts them while the file is read and steps through all of it.

## 0.5.60
- A new terminal's tab appears at once; when its shell is slow to start, a spinner shows until it is there.
- A terminal whose shell cannot start keeps its tab; a notice says why and offers Try Again.

## 0.5.59
- Edit in the tab of a change Claude Code asks about lets you change the proposed text before Accept.

## 0.5.58
- A change Claude Code asks about opens in a tab beside the file as it is now, with Accept and Reject.
- Add to Chat in the menu of a text, a file or a folder puts the selected lines or the file into Claude Code's prompt.
- Claude Code started in a terminal of the app is connected to its window at once, without `/ide`; `CLAUDE_CODE_AUTO_CONNECT_IDE=false` in your environment turns that off.

## 0.5.57
- Find in a file has a third toggle: regular expressions.
- With match case off, find treats capital and small letters of every alphabet as the same.
- A match stays within one line.
- With regular expressions on, the replacement puts in the found groups: $1, $2.
- Find no longer holds up the window in a long text.
- The Editor no longer has a Save button; Ctrl+S saves.

## 0.5.56
- The Markdown preview is a page that is easy to read: clear headings, quotes, tables and lists, and code in the colours of its language.
- Internal changes: a terminal that survives a restart will come back with its screen and history.

## 0.5.55
- Terminals come back under the names they had.
- A launch in which a part cannot run no longer loses the folder's kept layout.

## 0.5.54
- A tab you drag now moves with the pointer, and the other tabs make room for it.

## 0.5.53
- Agents can open terminals you see as tabs with a robot, run commands in them and read the result. In your own terminals an agent reads, types or closes only after you allow it; before it types you see the exact text.
- An agent started in a terminal of the app connects to that window at once, also when several windows have the folder open.

## 0.5.52
- The file tree shows folder icons and indent guides, names of open files in white, and a bar on the file the editor shows.

## 0.5.51
- You can name a terminal's tab: double-click it, or Rename… in its menu. An empty name brings the old one back.

## 0.5.50
- Internal changes only.
- An image can be zoomed: turn the wheel over it or use the buttons under it, drag to move it, double-click for its own size and back.

## 0.5.49
- The app looks for its updates under a new name, so that later builds can bring a second program.

## 0.5.48
- The line between two panels, or beside the side bar, lets go of the pointer when you release the mouse button, also after a very quick press.

## 0.5.47
- You can select and copy text in a large file: with the mouse or Ctrl+A, up to 16 MB at a time; Shift with the arrow keys extends a selection.

## 0.5.46
- An update now carries a second small program.

## 0.5.45
- Agents (Claude Code, Codex and others) can see the open file and the selection, and show you files in the window, through MCP. Off until you switch it on with the robot button in the title bar, which also gives the command to connect an agent.
- Claude Code no longer keeps a selection or an open file in its prompt after you close the file or hide the Editor.

## 0.5.44
- `true`, `false`, `null` and Python's `None` are blue in the editor, the blue of the keywords.

## 0.5.43
- A large file follows changes on disk: appended lines appear, a rewritten file is shown anew where you were, a deleted one is marked.
- Going far into a very long line of a large file no longer holds up scrolling.

## 0.5.42
- On Windows the editor saves files that already exist, and keeps their access rights and attributes.
- A click on the Editor's icon hides the panel again when the tab shows a Markdown preview, and Ctrl+S saves there too.
- A click on a file name in the terminal, such as `src/main.rs:12`, opens the file in the editor at that line, in Claude Code too.
- A file opened with Simple IDE from outside (`simple-ide <file>`, an agent, on Linux also the file manager) opens in the window that has its project; without one, a new window opens the project and the file. It used to give an empty window.

## 0.5.41
- The editor's notices and tab tooltips name a file by its path below the open folder, or with `~` below your home folder, instead of the whole path.
- A file that does not open says why on the second line: a zero byte, UTF-16 without a byte-order mark, no permission, gone, not a regular file.
- With nothing shown, the work area offers New Terminal again, and Enter opens one after the last terminal is closed.
- The Editor's icon at the bottom is a file with code.
- The three buttons of "Restart to update?" with unsaved files stay in one row.
- A tab's tooltip no longer covers the question asked at that tab.
- "Restart to update?" says that your files open again too.
- Compare shows a grey band where one side has no line opposite the other, and the first words of the notices above a file are white.

## 0.5.40
- When a file changes on disk, the cursor, the selection and the text on the screen stay where you were reading, also when lines were added or removed above.

## 0.5.39
- Claude Code's `/ide` finds the window: the open file and the text selected in the editor go into the chat's context (of a selection over 64 KB, only the file). To see Claude's changes in the terminal while connected, set Diff tool to terminal in its `/config`.
- Compare finds the changes in large files faster and no longer gives up on very different ones.

## 0.5.38
- A right-click in the terminal opens a menu with Copy and Paste. In a program that uses the mouse itself, hold Shift.
- The file tree marks the files open in the editor with a bookmark.

## 0.5.37
- A large file (50 MB and more, over 2 million lines, or a very long line among many) now opens read-only and is read as you scroll: wheel, scroll bars, arrow and page keys, Ctrl+Home and Ctrl+End, with syntax colours. The end shows without waiting for the whole file.

## 0.5.36
- The temporary tab, which the next clicked file replaces, stands first and is marked by a box and a gap.

## 0.5.35
- A tab's menu closes tabs: this one, the others, those to its right or left, or all of them, with one question if something would be lost.

## 0.5.34
- Find highlights the current match and the other matches in their own colours.
- The selection stays visible in an editor without the focus, and the active indent guide is brighter.
- Undo of changes made by other programs keeps up to 64 MB of text a file; the oldest are forgotten first, and typing older than a forgotten change with them.

## 0.5.33
- When a save finds the file changed by another program, Compare shows the disk's version beside your edits, with Overwrite and Back to Editing. Unchanged lines far from a change are folded; a click opens them. A file with a line over 64 KB is not compared.

## 0.5.32
- Tabs in the terminal and in the editor can be dragged to another place in their strip.

## 0.5.31
- Tab in the editor inserts four spaces in every file (it was two); Shift+Tab takes up to four away, or a tab.
- A tab character is drawn four columns wide, and the indent guides stand four columns apart (both were two).

## 0.5.30
- A change made while the tree is still reading a slow folder no longer stays missing until the next change there.

## 0.5.29
- Find in a file can match whole words only.
- The editor highlights the indent guide of the block the cursor is in.
- Shift+Insert pastes and Ctrl+Insert copies in the editor and in text fields.
- The interface library is updated; small fixes to indenting, pasting and the Markdown preview come with it.

## 0.5.28
- Enter on a file in the tree shows the cursor in its text at once, not only after the next key or pointer move.

## 0.5.27
- The editor uses the window's own dark background, with a visible current line and new colours for line numbers. The selection and the cursor have new colours in every text field.
- Large text files open much faster: a 10 MB file of many lines shows in under a second and no longer freezes the window for about 10 seconds.
- A text file of 1 MB or more has its tab at once, with a loading bar until the text shows.
- The editor's text is the same size as the terminal's, and its scroll bars look like the file tree's. The cursor no longer blinks, in every text field.
- Find shows the first match as you type, and closing the bar leaves the current match selected, so typing goes where you look.
- Long lines no longer wrap in the editor: scroll sideways to read them. A short file with a very long line (over 16 KB, such as minified JSON) still wraps, also when such a line is pasted in.

## 0.5.26
- A click on a file in the tree shows it in a preview tab (italic name) that the next click reuses; a double click, Enter or an edit keeps it.
- Open files with the same name show the folder that tells them apart.
- A file opened through a link or another spelling of its path goes to the tab it already has.
- A file still being read when you open another project no longer shows up in the new one.

## 0.5.25
- An open image shows the new picture when its file changes, and its tab name is struck through when the file is deleted.
- The Editor panel has a Save button; it is off when there is nothing to save and for files that cannot be saved.
- A file made read-only while it is open is no longer written over; the save says why.
- A save that fails now says what to do about it, and the message goes away once a later save of the file works.
- Overwrite clicked while the file is still being saved is no longer lost.
- A close or a restart that saves a file while it is already being saved now waits for that save instead of being refused.
- A click on a file too large for the editor now says so instead of doing nothing.

## 0.5.24
- An open file that another program changes shows the new text by itself when you have not edited it; the cursor and the scroll stay, and Ctrl+Z brings the earlier text back. A tab with your edits keeps them, and the next save asks.
- An open file that is deleted or moved away has its tab name struck through and says so; the mark goes when the file comes back.
- Closing a tab whose file is gone asks before the text is lost.

## 0.5.23
- A click on an image in the tree opens it in a read-only tab, fitted to the panel, on a checkerboard where it is transparent; one that cannot be read gives a message.

## 0.5.22
- Saving a file that another program changed now shows a warning with an Overwrite button; nothing is replaced until you press it.
- Saving a file that was deleted or moved away writes it again at its old place.
- A click on a notice no longer reaches the panel beneath it.

## 0.5.21
- The pointer on a menu row no longer lights the file tree row beneath the menu.

## 0.5.20
- The right-click menus are ordered and split into groups by lines: create, open, copy, paths, rename and delete.
- A file you cannot write, or one that is not valid UTF-8 or UTF-16, opens read-only with a lock and a line saying why.
- Saving a file you did not change no longer rewrites it.

## 0.5.19
- Closing a tab or the window, opening another project here and restarting for an update now ask before unsaved text is lost.

## 0.5.18
- The app looks for a new version on GitHub at start and every hour, downloads it and offers the update.
- Fixed: uneven letter spacing in the terminal on macOS.

## 0.5.17
- A click on a menu row no longer reaches the tree row beneath it.
- Replace makes the copy first and only then moves the old file to the trash.
- The divider beside the file tree no longer covers the tree's scroll bar.
- Keeping the layout no longer blocks the window.
- Files closed while the layout is being restored stay closed.

## 0.5.16
- Ctrl or Shift click selects several rows in the file tree; Copy and Delete act on all of them.

## 0.5.15
- Paste asks when a name is taken: Replace, Keep Both or Skip, and Replace All or Skip All for several files.

## 0.5.14
- Files copied in a file manager can be pasted into the tree.
- An image from the clipboard is pasted as a file of the right type.

## 0.5.13
- Copy and Paste of files and folders in the file tree.

## 0.5.12
- Open files follow a rename made in the tree.
- Open in Terminal opens a terminal in the chosen folder.

## 0.5.11
- Rename files and folders in the tree.

## 0.5.10
- Delete moves files and folders to the trash.

## 0.5.9
- Fixed: the files of a kept layout did not open again at launch.

## 0.5.8
- A right click below the tree's rows creates files and folders in the open folder itself.

## 0.5.7
- Copy a file's name, full path or relative path from the tree.
- New File and New Folder; a name with `/` creates the folders on the way.

## 0.5.6
- The layout is kept between launches: open files, terminals, panels and the side bar's width. Shells start anew.
- The number badges on the icons are yellow.

## 0.5.5
- The side bar can be resized by dragging its edge.

## 0.5.4
- A click on the Editor's icon hides it, so a terminal can fill the whole area.
- A panel can be moved to any edge from its menu.

## 0.5.3
- The Markdown preview shows local images.

## 0.5.2
- Markdown files open as a preview, with a switch to the source.

## 0.5.1
- Syntax highlighting in the Editor.

## 0.5.0
- The Editor: open, edit and save text files.

## 0.4.0
- Recent projects on the start screen and an Open Project list in the window.
- Closing a terminal that runs a program asks first.

## 0.3.4
- Internal changes only.

## 0.3.3
- The file tree's scroll bar has its own lane and no longer covers the names.

## 0.3.2
- Programs in the terminal can use the mouse.
- Smoother drawing of programs such as Claude Code.

## 0.3.1
- Fixed: scrolling in the terminal.

## 0.3.0
- The app offers a new build, installs it and restarts.
