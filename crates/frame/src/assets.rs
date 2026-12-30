//! The icons: the kit's default set plus the few Lucide icons the kit leaves out of it (the Terminal kind's, the panel list's,
//! the Editor's, the File tree's, the agents', the menus', Settings').

use std::borrow::Cow;

use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::{AssetSource, Result, SharedString};

icon_assets!(
    ExtraIcons,
    [
        Blocks,
        Bookmark,
        Bot,
        Terminal,
        Check,
        Columns2,
        Crosshair,
        Eye,
        EyeOff,
        FileCode,
        FilePlus,
        FolderPlus,
        FolderTree,
        GitCompare,
        Globe,
        Keyboard,
        Link,
        Link2Off,
        Lock,
        PanelBottom,
        PanelLeft,
        PanelRight,
        PanelTop,
        Pencil,
        Regex,
        Rows2,
        Save,
        UserRound,
        X
    ]
);

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match ExtraIcons.load(path)? {
            Some(bytes) => Ok(Some(bytes)),
            None => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}
