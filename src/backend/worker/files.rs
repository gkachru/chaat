use super::*;

impl Worker {
    /// Answers `AccountCommand::Files` from the local cache only.
    pub(super) fn files(&mut self) {
        let Some(account) = &self.account else { return };
        let store = Arc::clone(&account.store);
        let out = self.out.clone();
        tokio::spawn(async move {
            let list = {
                let store = store.lock().unwrap_or_else(|p| p.into_inner());
                store.shared_files(500).unwrap_or_else(|_| {
                    log::warn!("could not read the cached shared files");
                    Vec::new()
                })
            };
            out.send(AccountEvent::Files(list));
        });
    }
}
