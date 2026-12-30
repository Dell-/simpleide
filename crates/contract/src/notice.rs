//! The notices a part posts and the port it posts them through.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::App;

/// A notice a component posts through the notices port; the frame assigns the id and maps it to its own model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub detail: String,
    /// The part of `title` that is a path.
    pub path: Option<Range<usize>>,
    /// The part of `detail` that is a path.
    pub detail_path: Option<Range<usize>>,
    /// How serious it is.
    pub tone: Tone,
    /// Buttons of the notice.
    pub actions: Vec<NoticeAction>,
}

/// How serious a notice is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Error,
    Warning,
    Info,
}

/// What a notice's button does; two are equal when they are the same closure.
#[derive(Clone)]
pub struct NoticeRun(Rc<dyn Fn(&mut App)>);

impl NoticeRun {
    pub fn new(run: impl Fn(&mut App) + 'static) -> Self {
        Self(Rc::new(run))
    }

    pub fn run(&self, cx: &mut App) {
        (self.0)(cx);
    }
}

impl std::fmt::Debug for NoticeRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NoticeRun")
    }
}

impl PartialEq for NoticeRun {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for NoticeRun {}

/// A button of a notice (Compare, Overwrite).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeAction {
    pub label: String,
    pub primary: bool,
    pub run: NoticeRun,
}

/// What `PostNotice::post` gives back: the poster dismisses its notice with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoticeKey(pub u64);

/// What a part calls to post a notice (the frame shows it); the frame hands one to every maker in `Ports`. It does
/// nothing once the window is gone.
#[derive(Clone)]
pub struct PostNotice {
    post: Rc<PostFn>,
    dismiss: Rc<DismissFn>,
}

type PostFn = dyn Fn(Notice, &mut App) -> NoticeKey;
type DismissFn = dyn Fn(NoticeKey, &mut App);

impl PostNotice {
    pub fn new(post: impl Fn(Notice, &mut App) -> NoticeKey + 'static, dismiss: impl Fn(NoticeKey, &mut App) + 'static) -> Self {
        Self { post: Rc::new(post), dismiss: Rc::new(dismiss) }
    }

    /// Shows the notice; the key dismisses it.
    pub fn post(&self, notice: Notice, cx: &mut App) -> NoticeKey {
        (self.post)(notice, cx)
    }

    /// Closes the notice of `key`; a key already dismissed (or never given) does nothing.
    pub fn dismiss(&self, key: NoticeKey, cx: &mut App) {
        (self.dismiss)(key, cx);
    }
}
