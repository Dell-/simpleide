//! What the folder watch reports to the view.

use super::*;

impl TreeView {
    pub(super) fn refresh_from_watch(&mut self, batch: &[DiskChange], cx: &mut Context<Self>) {
        self.uncounted(|this| this.refresh(batch, cx));
    }

    /// Lists a folder again whose listing ran while the watch reported a change.
    pub(super) fn load_again(&mut self, request: LoadRequest, cx: &mut Context<Self>) {
        #[cfg(feature = "test-support")]
        {
            self.repeats += 1;
        }
        self.uncounted(|this| this.load(request, None, cx));
    }

    /// The watch reports when it pleases (a newly watched folder once more), so the tests' count leaves its listings out.
    fn uncounted(&mut self, list: impl FnOnce(&mut Self)) {
        #[cfg(feature = "test-support")]
        let asked = self.loads;
        list(self);
        #[cfg(feature = "test-support")]
        {
            self.loads = asked;
        }
    }

    /// Lists again the loaded directories a batch of disk changes touched (the batch is the debounce).
    fn refresh(&mut self, batch: &[DiskChange], cx: &mut Context<Self>) {
        // One listing per directory: of a batch, only the latest request is worth running.
        let mut requests: Vec<LoadRequest> = Vec::new();
        for request in batch.iter().flat_map(|change| self.tree.refresh(change)) {
            match requests.iter_mut().find(|r| r.path == request.path) {
                Some(earlier) => *earlier = request,
                None => requests.push(request),
            }
        }
        for request in requests {
            self.load(request, None, cx);
        }
    }
}
